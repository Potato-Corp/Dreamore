//! Карта мира на весь экран: перетаскивание, масштаб к курсору, метки.
//!
//! Обновление внешнего вида (этапы 6–7, docs/archive/APPEARANCE.md):
//! - сверху строка: координаты и биом игрока (и точки под курсором);
//! - слева кнопки День / Ночь / Пещеры / Злые мобы / Мирные мобы; при «Пещерах» — ползунок
//!   уровня по Y (показывается только открытое: этаж, где игрок не был, пустой);
//! - снизу «Перерисовать карту» (полный сброс, второе нажатие подтверждает) и «Метки» —
//!   список меток: переименовать, удалить, телепорт (только с читами).
//!
//! Кнопки — прямоугольники в точках интерфейса (`WorldView::hits`), нажатия разбирает `input`.

use super::compose::{View, compose_view, screen_to_world, world_to_screen, zoom_around_cursor};
use super::data::{ColumnQueue, Layer, MapData, biome_at, biome_name, column};
use super::waypoints::{ICON, Icons, Kind, Modal, Waypoints};
use super::{Arrow, MapInput, MapMob, MapStats, MapUi, Z_MAP, arrow_frame, boxed, label, map_image};
use crate::camp::mine;
use crate::player::Player;
use crate::style::Fonts;
use crate::world::terrain;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

pub const ZOOM_MIN: f32 = 0.125;
pub const ZOOM_MAX: f32 = 16.0;
/// Множитель масштаба на щелчок колеса и время плавного хода, с.
const ZOOM_STEP: f32 = 1.35;
const ZOOM_SECS: f32 = 0.1;
/// Сколько пустоты вокруг открытого можно показать, блоков.
const MARGIN: f32 = 32.0;
/// Скорость стрелок, пикселей картинки в секунду.
const PAN: f32 = 260.0;
/// Нажатие короче этого сдвига — щелчок, а не перетаскивание (пиксели картинки).
const CLICK: f32 = 2.0;
/// Физических точек на пиксель карты: 3 при 1080.
const SPLIT: f32 = 360.0;
const VOID: [u8; 4] = [0; 4];

/// Раскладка кнопок (точки интерфейса).
const BAR_TOP: f32 = 34.0;
const BAR_BOTTOM: f32 = 46.0;
const LEFT: f32 = 14.0;
const TOP: f32 = BAR_TOP + 14.0;
const BTN_W: f32 = 170.0;
const BTN_H: f32 = 30.0;
const STEP: f32 = 34.0;
/// Ползунок пещер: дорожка под кнопками.
const SLIDER_W: f32 = 28.0;
const SLIDER_H: f32 = 220.0;
const SLIDER_TOP: f32 = TOP + 5.0 * STEP + 34.0;
/// Пределы ползунка по Y: от верха шахты до дна нижнего этажа.
const CAVE_TOP: f32 = mine::MINE_TOP - 0.5;
const CAVE_BOTTOM: f32 = mine::Y_LO;
/// Список меток.
const LIST_W: f32 = 640.0;
const ROW: f32 = 34.0;
/// Второе нажатие «Перерисовать» засчитывается столько секунд.
const CONFIRM_SECS: f32 = 3.0;
/// Точек мобов на карте не больше.
const MOB_DOTS: usize = 48;

const HOSTILE: Color = Color::srgb(1.0, 0.25, 0.22);
const PEACEFUL: Color = Color::srgb(0.45, 1.0, 0.6);
const OFF: Color = Color::srgb(0.42, 0.44, 0.46);

#[derive(Component)]
pub struct WorldRoot;
#[derive(Component)]
pub struct WorldPicture;
#[derive(Component)]
pub struct WorldPanel;
#[derive(Component)]
pub struct WorldLine;
#[derive(Component)]
pub struct WorldIcon(u32);
#[derive(Component)]
pub struct WorldMob;

/// Куда можно нажать на экране карты.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Day,
    Night,
    Caves,
    Hostile,
    Peaceful,
    Slider,
    Redraw,
    List,
    Close,
    /// Фон списка меток: нажатие никуда не проходит.
    Panel,
    Rename(u32),
    Delete(u32),
    Tp(u32),
}

/// Плавный ход масштаба: откуда, куда, прошло секунд, точка экрана.
#[derive(Clone, Copy, Debug)]
struct Tween {
    from: f32,
    to: f32,
    t: f32,
    at: Vec2,
}

/// Строка списка меток: номер, имя, место, слой, цвет, вид, видна ли.
type PointRow = (u32, String, IVec3, Layer, [u8; 3], Kind, bool);

/// Что нарисовано в панели (перерисовать, только если изменилось).
#[derive(Clone, PartialEq, Debug)]
struct PanelKey {
    win: IVec2,
    night: bool,
    caves: bool,
    cave_y: i32,
    hostile: bool,
    peaceful: bool,
    hover: Option<Hit>,
    revealed: Vec<Layer>,
    list: bool,
    scroll: usize,
    points: Vec<PointRow>,
    cheats: bool,
    confirm: bool,
    dragging: bool,
}

/// Вид карты.
#[derive(Resource)]
pub struct WorldView {
    layer: Layer,
    center: Vec2,
    zoom: f32,
    tween: Option<Tween>,
    /// Перетаскивание: где нажали и сдвинулись ли.
    drag: Option<(Vec2, Vec2, bool)>,
    drawn: Option<(View, u64, u64)>,
    buf: Vec<u8>,
    /// Размер картинки и точек интерфейса на её пиксель.
    size: UVec2,
    k: f32,
    /// Кнопки и места для нажатий (последние — сверху).
    hits: Vec<(Rect, Hit)>,
    panel_key: Option<PanelKey>,
    /// Карта ночью (темнее и синее).
    night: bool,
    /// Режим пещер и выбранная высота.
    caves: bool,
    cave_y: f32,
    slider_drag: bool,
    /// Показывать злых и мирных мобов.
    hostile: bool,
    peaceful: bool,
    /// Сколько ещё ждём второго нажатия «Перерисовать».
    confirm: f32,
    /// Первая видимая строка списка меток.
    scroll: usize,
}

impl Default for WorldView {
    fn default() -> Self {
        Self {
            layer: Layer::Surface,
            center: Vec2::ZERO,
            zoom: 2.0,
            tween: None,
            drag: None,
            drawn: None,
            buf: Vec::new(),
            size: UVec2::ONE,
            k: 1.0,
            hits: Vec::new(),
            panel_key: None,
            night: false,
            caves: false,
            cave_y: mine::level_y(0),
            slider_drag: false,
            hostile: true,
            peaceful: true,
            confirm: 0.0,
            scroll: 0,
        }
    }
}

impl WorldView {
    pub fn view(&self) -> View {
        View { layer: self.layer, center: self.center, px_per_block: self.zoom, size: self.size, angle: 0.0, round: false, void: VOID }
    }

    /// Открыть на игроке.
    pub fn open_at(&mut self, pos: Vec3) {
        self.set_layer(Layer::at(pos));
        if self.caves {
            self.cave_y = pos.y.clamp(CAVE_BOTTOM, CAVE_TOP);
        }
        self.center = pos.xz();
        self.tween = None;
        self.drag = None;
        self.slider_drag = false;
    }

    pub fn set_zoom(&mut self, z: f32) {
        self.zoom = z.clamp(ZOOM_MIN, ZOOM_MAX);
        self.tween = None;
    }

    /// Слой карты; «Пещеры» включаются сами, если слой подземный.
    pub fn set_layer(&mut self, l: Layer) {
        self.layer = l;
        self.caves = l != Layer::Surface;
        if let Layer::Mine(f) = l
            && cave_layer(self.cave_y) != l
        {
            self.cave_y = mine::level_y(f as usize);
        }
    }

    fn set_cave_y(&mut self, y: f32) {
        self.cave_y = y.clamp(CAVE_BOTTOM, CAVE_TOP);
        self.layer = cave_layer(self.cave_y);
    }
}

/// Слой шахты на этой высоте (ползунок всегда ниже верха шахты).
pub fn cave_layer(y: f32) -> Layer {
    Layer::at(Vec3::new(0.0, y.min(CAVE_TOP), 0.0))
}

/// Высота по доле дорожки ползунка (0 — верх) и обратно.
pub fn slider_y(frac: f32) -> f32 {
    CAVE_TOP + (CAVE_BOTTOM - CAVE_TOP) * frac.clamp(0.0, 1.0)
}

pub fn slider_frac(y: f32) -> f32 {
    ((y - CAVE_TOP) / (CAVE_BOTTOM - CAVE_TOP)).clamp(0.0, 1.0)
}

/// Ночная карта: тот же рисунок, темнее и синее. Пустота не трогается.
pub fn night_tint(buf: &mut [u8]) {
    for px in buf.as_chunks_mut::<4>().0 {
        if px[3] == 0 {
            continue;
        }
        px[0] = (px[0] as f32 * 0.32 + 6.0) as u8;
        px[1] = (px[1] as f32 * 0.38 + 10.0) as u8;
        px[2] = (px[2] as f32 * 0.55 + 30.0) as u8;
    }
}

/// Сколько строк списка меток помещается в окно высотой `h`.
fn list_rows(h: f32) -> usize {
    (((h - BAR_TOP - BAR_BOTTOM - 120.0) / ROW).max(0.0) as usize).clamp(3, 12)
}

/// Рамка списка меток для окна и числа строк.
fn list_rect(win: Vec2, rows: usize) -> Rect {
    let h = 52.0 + rows as f32 * ROW + 12.0;
    let min = Vec2::new(((win.x - LIST_W) * 0.5).max(0.0), ((win.y - h) * 0.5).max(BAR_TOP));
    Rect::from_corners(min, min + Vec2::new(LIST_W, h))
}

/// Центр вида не уходит от открытого дальше полей.
fn clamp_center(center: Vec2, bounds: Option<IRect>, player: Vec2) -> Vec2 {
    let (lo, hi) = bounds.map_or((player, player), |b| (b.min.as_vec2(), b.max.as_vec2() + 1.0));
    center.clamp(lo - MARGIN, hi + MARGIN)
}

/// Соседний открытый слой.
fn next_layer(list: &[Layer], now: Layer, d: i32) -> Layer {
    let Some(i) = list.iter().position(|l| *l == now) else {
        return list.first().copied().unwrap_or(now);
    };
    list[(i as i32 + d).clamp(0, list.len() as i32 - 1) as usize]
}

pub fn spawn(mut commands: Commands, mut images: ResMut<Assets<Image>>, fonts: Res<Fonts>) {
    let blank = images.add(map_image(UVec2::ONE, vec![0; 4]));
    let full = || Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), overflow: Overflow::clip(), ..default() };
    let waves = images.add(waves_image());
    let compass = images.add(compass_image());
    let marker = images.add(compass_marker());
    commands.spawn((WorldRoot, full(), BackgroundColor(super::OCEAN), GlobalZIndex(Z_MAP), Visibility::Hidden)).with_children(|r| {
        // Море: плитка с волнами и сеткой (лежит под картой).
        r.spawn((
            full(),
            ImageNode { image: waves, image_mode: bevy::ui::widget::NodeImageMode::Tiled { tile_x: true, tile_y: true, stretch_value: 3.0 }, ..default() },
            Pickable::IGNORE,
        ));
        // Компас в правом нижнем углу: роза крутится вслед за взглядом игрока (`compass`),
        // засечка сверху — куда ты смотришь.
        r.spawn((
            Node { position_type: PositionType::Absolute, right: Val::Px(18.0), bottom: Val::Px(BAR_BOTTOM + 14.0), width: Val::Px(96.0), height: Val::Px(96.0), ..default() },
            ZIndex(4),
            Pickable::IGNORE,
        ))
        .with_children(|c| {
            c.spawn((CompassRose, Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }, ImageNode::new(compass), Pickable::IGNORE));
            c.spawn((Node { position_type: PositionType::Absolute, top: Val::Px(-14.0), width: Val::Percent(100.0), height: Val::Px(12.0), ..default() }, ImageNode::new(marker), Pickable::IGNORE));
        });
        r.spawn((WorldPicture, Node { position_type: PositionType::Absolute, ..default() }, ImageNode::new(blank), Pickable::IGNORE));
        r.spawn((Arrow::World, Node { position_type: PositionType::Absolute, ..default() }, ImageNode::default(), ZIndex(3), Pickable::IGNORE));
        for _ in 0..MOB_DOTS {
            r.spawn((
                WorldMob,
                Node { position_type: PositionType::Absolute, border: UiRect::all(Val::Px(1.0)), ..default() },
                BackgroundColor(PEACEFUL),
                BorderColor::all(Color::srgb(0.06, 0.06, 0.06)),
                ZIndex(2),
                Pickable::IGNORE,
                Visibility::Hidden,
            ));
        }
        // Верхняя строка: координаты и биом.
        r.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                top: Val::Px(0.0),
                height: Val::Px(BAR_TOP),
                padding: UiRect::axes(Val::Px(14.0), Val::Px(6.0)),
                border: UiRect::bottom(Val::Px(2.0)),
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(super::DARK.with_alpha(0.92)),
            BorderColor::all(super::LINE),
            ZIndex(4),
            Pickable::IGNORE,
        ))
        .with_children(|b| {
            b.spawn((WorldLine, Text::new(""), fonts.text(17.0), TextColor(Color::WHITE), Pickable::IGNORE));
        });
        // Нижняя полоса под кнопками.
        r.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                bottom: Val::Px(0.0),
                height: Val::Px(BAR_BOTTOM),
                border: UiRect::top(Val::Px(2.0)),
                ..default()
            },
            BackgroundColor(super::DARK.with_alpha(0.92)),
            BorderColor::all(super::LINE),
            ZIndex(4),
            Pickable::IGNORE,
        ));
        r.spawn((WorldPanel, full(), ZIndex(5), Pickable::IGNORE));
    });
}

/// Плитка моря 32×32: тёмные гребни волн и пунктир сетки по краю (рисуется ×3).
fn waves_image() -> Image {
    let n = 32usize;
    let mut buf = vec![0u8; n * n * 4];
    let mut put = |x: usize, y: usize, c: [u8; 4]| {
        let i = (y % n * n + x % n) * 4;
        buf[i..i + 4].copy_from_slice(&c);
    };
    let crest = [190, 230, 240, 34];
    let shade = [10, 30, 45, 40];
    for (x0, y0) in [(4usize, 6usize), (20, 14), (9, 24)] {
        // Волна «︶︵»: два пикселя вверх, три вниз.
        for (dx, dy) in [(0, 1), (1, 0), (2, 0), (3, 1), (4, 1), (5, 0)] {
            put(x0 + dx, y0 + dy, crest);
            put(x0 + dx, y0 + dy + 1, shade);
        }
    }
    for k in (0..n).step_by(3) {
        put(k, 0, [200, 235, 245, 16]);
        put(0, k, [200, 235, 245, 16]);
    }
    super::map_image(UVec2::splat(n as u32), buf)
}

/// Роза компаса (крутится).
#[derive(Component)]
pub struct CompassRose;

/// Компас как настоящий: роза поворачивается, когда игрок поворачивается, N всегда смотрит
/// на север относительно взгляда. Стрелка догоняет с лёгким перелётом и покачиванием.
pub fn compass(
    time: Res<Time<Real>>,
    player: Query<&crate::player::Player>,
    mut rose: Query<&mut UiTransform, With<CompassRose>>,
    mut st: Local<(f32, f32, bool)>,
) {
    let (Ok(p), Ok(mut tf)) = (player.single(), rose.single_mut()) else { return };
    // Курс по часовой от севера (−Z); север на экране — против курса.
    let goal = p.yaw;
    if !st.2 {
        *st = (goal, 0.0, true);
    }
    let dt = time.delta_secs().min(0.05);
    let mut d = (goal - st.0).rem_euclid(std::f32::consts::TAU);
    if d > std::f32::consts::PI {
        d -= std::f32::consts::TAU;
    }
    // Пружина с затуханием: стрелка чуть перелетает и успокаивается.
    st.1 += (d * 60.0 - st.1 * 7.0) * dt;
    st.0 += st.1 * dt;
    // Стоящая стрелка не будит раскладку интерфейса (`ui_idle`): сдвиг меньше четверти градуса не виден.
    let want = Rot2::radians(st.0);
    if tf.rotation.angle_to(want).abs() > 0.004 {
        tf.rotation = want;
    }
}

/// Засечка «куда смотрю» над розой: треугольник остриём вниз, 32×4.
fn compass_marker() -> Image {
    let (w, h) = (32i32, 4i32);
    let mut buf = vec![0u8; (w * h * 4) as usize];
    for t in 0..h {
        for dx in -(3 - t)..=(3 - t) {
            let i = ((t * w + 16 + dx) * 4) as usize;
            buf[i..i + 4].copy_from_slice(&[255, 214, 90, 255]);
        }
    }
    super::map_image(UVec2::new(w as u32, h as u32), buf)
}

/// Роза ветров 32×32 с центром посередине (чтобы крутилась на месте): север красный, буква N сверху.
fn compass_image() -> Image {
    let n = 32i32;
    let mut buf = vec![0u8; (n * n * 4) as usize];
    let mut put = |x: i32, y: i32, c: [u8; 4]| {
        if (0..n).contains(&x) && (0..n).contains(&y) {
            let i = ((y * n + x) * 4) as usize;
            buf[i..i + 4].copy_from_slice(&c);
        }
    };
    let (cx, cy) = (16, 16);
    // Подложка и кольцо.
    for y in 0..n {
        for x in 0..n {
            let r = (((x - cx) * (x - cx) + (y - cy) * (y - cy)) as f32).sqrt();
            if r < 10.0 {
                put(x, y, [20, 34, 40, 150]);
            }
        }
    }
    for k in 0..96 {
        let a = k as f32 / 96.0 * std::f32::consts::TAU;
        put(cx + (a.cos() * 10.5).round() as i32, cy + (a.sin() * 10.5).round() as i32, [230, 225, 205, 220]);
    }
    // Стрелки: север красная, юг светлая, запад и восток короче.
    for t in 0..9 {
        let w = (9 - t) / 3;
        for dx in -w..=w {
            put(cx + dx, cy - 1 - t, if dx <= 0 { [235, 70, 55, 255] } else { [170, 40, 35, 255] });
            put(cx + dx, cy + 1 + t, if dx <= 0 { [240, 238, 225, 255] } else { [180, 178, 165, 255] });
        }
    }
    for t in 0..6 {
        let w = (6 - t) / 3;
        for dy in -w..=w {
            put(cx - 1 - t, cy + dy, [200, 198, 185, 255]);
            put(cx + 1 + t, cy + dy, [200, 198, 185, 255]);
        }
    }
    put(cx, cy, [40, 40, 40, 255]);
    // Буква N над кольцом.
    for y in 0..5 {
        put(14, y, [255, 255, 255, 255]);
        put(18, y, [255, 255, 255, 255]);
    }
    for k in 1..4 {
        put(14 + k, k, [255, 255, 255, 255]);
    }
    super::map_image(UVec2::splat(n as u32), buf)
}

/// Мышь и клавиши карты.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn input(
    time: Res<Time<Real>>,
    input: Res<MapInput>,
    (mut map, mut queue, rules): (ResMut<MapData>, ResMut<ColumnQueue>, Res<crate::rules::Rules>),
    mut points: ResMut<Waypoints>,
    mut ui: ResMut<MapUi>,
    mut w: ResMut<WorldView>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut player: Query<(&mut Player, &mut Transform)>,
) {
    let (Ok(win), Ok((mut pl, mut tf))) = (window.single(), player.single_mut()) else {
        return;
    };
    if !ui.open {
        return;
    }
    // Размер картинки: целое число физических точек на пиксель.
    let split = (win.physical_height() as f32 / SPLIT).round().max(1.0);
    let phys = Vec2::new(win.physical_width() as f32, win.physical_height() as f32);
    w.size = (phys / split).ceil().as_uvec2().max(UVec2::ONE);
    w.k = split / win.scale_factor();
    let dt = time.delta_secs().min(0.1);
    w.confirm = (w.confirm - dt).max(0.0);
    let cursor = input.cursor.map(|c| c / w.k);
    if ui.modal.is_none() && !ui.just_opened {
        let keys = &input.keys;
        let list = map.layers();
        // Слои: Ctrl + колесо, PageUp/PageDown.
        let ctrl = keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
        let mut step = keys.just_pressed(KeyCode::PageDown) as i32 - keys.just_pressed(KeyCode::PageUp) as i32;
        if ctrl && input.wheel != 0.0 {
            step -= input.wheel.signum() as i32;
        }
        if step != 0 {
            let l = next_layer(&list, w.layer, step);
            w.set_layer(l);
        }
        if keys.just_pressed(KeyCode::Home) {
            w.open_at(tf.translation);
        }
        let dir = |a: KeyCode, b: KeyCode| keys.pressed(b) as i32 as f32 - keys.pressed(a) as i32 as f32;
        let pan = Vec2::new(dir(KeyCode::ArrowLeft, KeyCode::ArrowRight), dir(KeyCode::ArrowUp, KeyCode::ArrowDown));
        let zoom = w.zoom;
        w.center += pan * PAN * dt / zoom;
        if let (Some(c), Some(logical)) = (cursor, input.cursor) {
            let hit = w.hits.iter().rev().find(|z| z.0.contains(logical)).map(|z| z.1);
            let over_list = ui.list && hit.is_some_and(|h| matches!(h, Hit::Panel | Hit::Rename(_) | Hit::Delete(_) | Hit::Tp(_) | Hit::Close));
            if !ctrl && input.wheel != 0.0 {
                if over_list {
                    let rows = list_rows(win.height());
                    let s = w.scroll as i32 - input.wheel.signum() as i32;
                    w.scroll = s.clamp(0, points.0.len().saturating_sub(rows) as i32) as usize;
                } else {
                    let now = w.tween.map_or(w.zoom, |t| t.to);
                    let to = (now * ZOOM_STEP.powf(input.wheel)).clamp(ZOOM_MIN, ZOOM_MAX);
                    w.tween = Some(Tween { from: w.zoom, to, t: 0.0, at: c });
                }
            }
            if input.mouse.just_pressed(MouseButton::Left) {
                match hit {
                    Some(h) => {
                        let r = slider_rect();
                        let frac = (logical.y - r.min.y) / r.height();
                        let rows = list_rows(win.height());
                        press(h, frac, rows, &mut w, &mut ui, &mut points, (&mut map, &mut queue), rules.cheats, (&mut tf, &mut pl));
                    }
                    // Нажатие мимо списка закрывает его.
                    None if ui.list => ui.list = false,
                    None => w.drag = Some((c, c, false)),
                }
            }
            if w.slider_drag {
                if input.mouse.pressed(MouseButton::Left) {
                    let r = slider_rect();
                    let y = slider_y((logical.y - r.min.y) / r.height());
                    w.set_cave_y(y);
                } else {
                    w.slider_drag = false;
                }
            }
            if let Some((start, last, moved)) = w.drag {
                let moved = moved || c.distance(start) > CLICK;
                if moved {
                    w.center -= (c - last) / zoom;
                    if let Some(t) = &mut w.tween {
                        t.at += c - last;
                    }
                }
                w.drag = Some((start, c, moved));
                if !input.mouse.pressed(MouseButton::Left) {
                    w.drag = None;
                    let v = w.view().snapped();
                    // Щелчок по метке — правка.
                    let hit = points
                        .on(w.layer)
                        .map(|p| (p, (world_to_screen(&v, p.pos.xz()) - start).abs().max_element()))
                        .filter(|p| p.1 <= ICON * 0.5)
                        .min_by(|a, b| a.1.total_cmp(&b.1));
                    if !moved && let Some((p, _)) = hit {
                        ui.modal = Some(Modal::edit(p));
                        ui.just_opened = true;
                    }
                }
            }
            if input.mouse.just_pressed(MouseButton::Right) && ui.modal.is_none() && !ui.list && hit.is_none() {
                let q = screen_to_world(&w.view().snapped(), c);
                let y = if w.layer == Layer::Surface { terrain::surface_y(q.x, q.y) } else { layer_y(w.layer, tf.translation) };
                ui.modal = Some(Modal::create(&points, Vec3::new(q.x, y, q.y), w.layer));
                ui.just_opened = true;
            }
        }
    } else {
        w.drag = None;
        w.slider_drag = false;
    }
    if let Some(mut t) = w.tween {
        t.t += dt;
        let x = (t.t / ZOOM_SECS).min(1.0);
        // Плавно в степенях: одинаково и вблизи, и вдали.
        let z = t.from * (t.to / t.from).powf(1.0 - (1.0 - x) * (1.0 - x));
        w.center = zoom_around_cursor(&w.view(), t.at, z);
        w.zoom = z;
        w.tween = (x < 1.0).then_some(t);
    }
    w.center = clamp_center(w.center, map.bounds(w.layer), tf.translation.xz());
}

fn slider_rect() -> Rect {
    Rect::from_corners(Vec2::new(LEFT, SLIDER_TOP), Vec2::new(LEFT + SLIDER_W, SLIDER_TOP + SLIDER_H))
}

/// Нажали кнопку карты.
#[allow(clippy::too_many_arguments)]
fn press(
    h: Hit,
    frac: f32,
    rows: usize,
    w: &mut WorldView,
    ui: &mut MapUi,
    points: &mut Waypoints,
    (map, queue): (&mut MapData, &mut ColumnQueue),
    cheats: bool,
    (tf, pl): (&mut Transform, &mut Player),
) {
    match h {
        Hit::Day | Hit::Night => {
            let night = h == Hit::Night;
            if w.night != night {
                w.night = night;
                w.drawn = None;
            }
        }
        Hit::Caves => {
            if w.caves {
                w.set_layer(Layer::Surface);
            } else {
                w.caves = true;
                let y = if tf.translation.y < mine::MINE_TOP { tf.translation.y } else { mine::level_y(0) };
                w.set_cave_y(y);
            }
        }
        Hit::Hostile => w.hostile = !w.hostile,
        Hit::Peaceful => w.peaceful = !w.peaceful,
        Hit::Slider => {
            w.slider_drag = true;
            w.set_cave_y(slider_y(frac));
        }
        Hit::Redraw => {
            if w.confirm > 0.0 {
                // Полный сброс: всё открытое забывается, вокруг игрока откроется заново.
                map.replace(MapData::default());
                queue.clear();
                w.drawn = None;
                w.confirm = 0.0;
                info!("карта: перерисована с нуля");
            } else {
                w.confirm = CONFIRM_SECS;
            }
        }
        Hit::List => {
            ui.list = !ui.list;
            w.scroll = 0;
        }
        Hit::Close => ui.list = false,
        Hit::Panel => {}
        Hit::Rename(id) => {
            if let Some(p) = points.get(id) {
                ui.modal = Some(Modal::edit(p));
                ui.just_opened = true;
            }
        }
        Hit::Delete(id) => {
            points.0.retain(|q| q.id != id);
            w.scroll = w.scroll.min(points.0.len().saturating_sub(rows));
        }
        Hit::Tp(id) => {
            if cheats && let Some(p) = points.get(id) {
                let to = p.pos + Vec3::Y * 0.6;
                info!("карта: телепорт к метке «{}» {:.0} {:.0} {:.0}", p.name, to.x, to.y, to.z);
                tf.translation = to;
                pl.velocity = Vec3::ZERO;
                ui.list = false;
                w.open_at(to);
            }
        }
    }
}

/// Можно ли удалить метку из списка (автоматические вернутся сами).
fn deletable(k: Kind) -> bool {
    matches!(k, Kind::Manual | Kind::Death | Kind::Locate)
}

/// Высота новой метки на слое шахты: игрока, если он там, иначе пол этажа.
fn layer_y(l: Layer, player: Vec3) -> f32 {
    match l {
        Layer::Mine(f) if Layer::at(player) != l => crate::camp::mine::level_y(f as usize),
        _ => player.y,
    }
}

/// Картинка карты, стрелка, метки, мобы, верхняя строка.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn draw(
    mut commands: Commands,
    (ui, map, points, arrows, input): (Res<MapUi>, Res<MapData>, Res<Waypoints>, Res<super::Arrows>, Res<MapInput>),
    mut w: ResMut<WorldView>,
    mut stats: ResMut<MapStats>,
    mut icons: ResMut<Icons>,
    mut images: ResMut<Assets<Image>>,
    mut root: Query<(Entity, &mut Visibility), With<WorldRoot>>,
    mut pic: Query<(&mut Node, &mut ImageNode), (With<WorldPicture>, Without<Arrow>, Without<WorldIcon>, Without<WorldMob>)>,
    mut arrow: Query<(&Arrow, &mut Node, &mut ImageNode, &mut Visibility), (Without<WorldRoot>, Without<WorldIcon>, Without<WorldMob>)>,
    mut marks: Query<(Entity, &WorldIcon, &mut Node, &mut Visibility), (Without<Arrow>, Without<WorldRoot>, Without<WorldMob>)>,
    mut dots: Query<
        (&mut Node, &mut BackgroundColor, &mut Visibility),
        (With<WorldMob>, Without<WorldPicture>, Without<Arrow>, Without<WorldIcon>, Without<WorldRoot>),
    >,
    (mobs, kevin): (Query<(&GlobalTransform, &MapMob)>, Option<Res<crate::dunes::kevin::Kevin>>),
    mut line: Query<&mut Text, With<WorldLine>>,
    player: Query<(&Player, &Transform)>,
    mut was: Local<bool>,
) {
    let (Ok((root, mut vis)), Ok((p, tf))) = (root.single_mut(), player.single()) else {
        return;
    };
    vis.set_if_neq(if ui.open { Visibility::Inherited } else { Visibility::Hidden });
    let opened = ui.open && !*was;
    *was = ui.open;
    if !ui.open {
        return;
    }
    let v = w.view().snapped();
    let k = w.k;
    let same = w.drawn.is_some_and(|(d, rev, epoch)| d == v && epoch == map.epoch() && !v.touched(&map, rev));
    if !same {
        let mut buf = std::mem::take(&mut w.buf);
        compose_view(&map, &v, &mut buf);
        if w.night {
            night_tint(&mut buf);
        }
        stats.pixels += (v.size.x * v.size.y) as u64;
        if let Ok((mut n, mut node)) = pic.single_mut() {
            let filled = match images.get_mut(&node.image) {
                Some(mut img) => match img.data.as_mut() {
                    Some(d) if d.len() == buf.len() => {
                        d.copy_from_slice(&buf);
                        true
                    }
                    _ => false,
                },
                None => false,
            };
            // Другой размер окна: новая картинка. Сравниваем и ширину: 2x8 и 4x4 одной длины.
            let resized = w.drawn.is_none_or(|d| d.0.size != v.size);
            if !filled || resized {
                images.remove(&node.image);
                node.image = images.add(map_image(v.size, buf.clone()));
                n.width = Val::Px(v.size.x as f32 * k);
                n.height = Val::Px(v.size.y as f32 * k);
            }
        }
        w.buf = buf;
    }
    if !same || w.drawn.is_some_and(|d| d.1 != map.rev()) {
        w.drawn = Some((v, map.rev(), map.epoch()));
    }
    for (a, mut n, mut img, mut vis) in &mut arrow {
        if *a != Arrow::World {
            continue;
        }
        vis.set_if_neq(if Layer::at(tf.translation) == v.layer { Visibility::Inherited } else { Visibility::Hidden });
        let h = arrows.0[arrow_frame(p.yaw)].clone();
        if img.image != h {
            img.image = h;
        }
        let s = super::ARROW as f32;
        let at = (world_to_screen(&v, tf.translation.xz()) - s * 0.5).round() * k;
        set(&mut n, at, s * k);
    }
    if points.is_changed() || opened {
        for (e, ..) in &marks {
            commands.entity(e).despawn();
        }
        commands.entity(root).with_children(|r| {
            for q in points.0.iter().filter(|q| q.visible) {
                let img = icons.get(&mut images, q.look());
                r.spawn((
                    WorldIcon(q.id),
                    Node { position_type: PositionType::Absolute, ..default() },
                    ImageNode::new(img),
                    ZIndex(2),
                    Pickable::IGNORE,
                    Visibility::Hidden,
                ));
            }
        });
    } else {
        for (_, m, mut n, mut vis) in &mut marks {
            let Some(q) = points.get(m.0).filter(|q| q.layer == v.layer) else {
                vis.set_if_neq(Visibility::Hidden);
                continue;
            };
            let at = (world_to_screen(&v, q.pos.xz()) - ICON * 0.5).round() * k;
            set(&mut n, at, ICON * k);
            vis.set_if_neq(Visibility::Inherited);
        }
    }

    // Мобы: злые (Кевин) и мирные (рыбы, морские жители) — точками, если включены.
    let mut list: Vec<(Vec2, bool)> = Vec::new();
    if v.layer == Layer::Surface {
        if w.hostile
            && let Some(kv) = kevin.as_deref()
            && kv.active
        {
            list.push((kv.head.pos.xz(), true));
        }
        for (g, m) in &mobs {
            if (m.hostile && w.hostile) || (!m.hostile && w.peaceful) {
                list.push((g.translation().xz(), m.hostile));
            }
        }
    }
    let mut it = list.into_iter();
    for (mut n, mut bg, mut vis) in &mut dots {
        let Some((at, hostile)) = it.next() else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let side = if hostile { 9.0 } else { 6.0 };
        let px = world_to_screen(&v, at) * k - side * 0.5;
        set(&mut n, px.round(), side);
        let c = if hostile { HOSTILE } else { PEACEFUL };
        if bg.0 != c {
            bg.0 = c;
        }
        vis.set_if_neq(Visibility::Inherited);
    }

    // Верхняя строка: где игрок и что под курсором.
    let at = tf.translation;
    let mut s = format!("X {:.0}  Y {:.0}  Z {:.0}   {}   {}", at.x, at.y, at.z, biome_name(biome_at(at.xz())), v.layer.name());
    let on_ui = input.cursor.is_some_and(|m| m.y < BAR_TOP || w.hits.iter().any(|z| z.0.contains(m)));
    if let Some(m) = input.cursor.filter(|_| !on_ui) {
        let under = screen_to_world(&v, m / k);
        let c = column(under);
        s += &format!("      курсор X {}  Z {}  {}", c.x, c.y, biome_name(biome_at(under)));
        if let Some(q) = points.on(v.layer).find(|q| (world_to_screen(&v, q.pos.xz()) - m / k).abs().max_element() <= ICON * 0.5) {
            s += &format!("   [{}]", q.name);
        }
    }
    s += &format!("   x{:.2}", w.zoom);
    for mut t in &mut line {
        if t.0 != s {
            t.0.clone_from(&s);
        }
    }
}

/// Значок другого игрока сети на карте мира.
#[derive(Component)]
pub struct WorldPeer(u32);

/// Другие игроки сети: головы их цвета ближе `players::WORLD_SHOW` от тебя, на показанном слое.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn draw_peers(
    mut commands: Commands,
    (ui, peers, time, w): (Res<MapUi>, Res<crate::net::Peers>, Res<Time<Real>>, Res<WorldView>),
    root: Query<Entity, With<WorldRoot>>,
    player: Query<&Transform, With<Player>>,
    mut marks: Query<(Entity, &WorldPeer, &mut Node, &mut Visibility), Without<WorldRoot>>,
    mut built: Local<super::players::Roster>,
    mut shown: Local<std::collections::HashMap<u32, bool>>,
) {
    let (Ok(root), Ok(tf)) = (root.single(), player.single()) else {
        return;
    };
    if !ui.open {
        return;
    }
    let k = w.k;
    let side = super::players::HEAD * k;
    let key = super::players::roster(&peers, side);
    if *built != key {
        for (e, ..) in &marks {
            commands.entity(e).despawn();
        }
        commands.entity(root).with_children(|r| {
            for (id, _, color) in &key.0 {
                super::players::spawn_head(r, WorldPeer(*id), *color, side);
            }
        });
        *built = key;
        return;
    }
    let v = w.view().snapped();
    let list = super::players::visible(&peers, time.elapsed_secs_f64(), tf.translation, v.layer, super::players::WORLD_SHOW, &mut shown);
    for (_, m, mut n, mut vis) in &mut marks {
        let Some(p) = list.iter().find(|p| p.id == m.0) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let at = (world_to_screen(&v, p.pos.xz()) - super::players::HEAD * 0.5).round() * k;
        set(&mut n, at, side);
        vis.set_if_neq(Visibility::Inherited);
    }
}

fn set(n: &mut Mut<Node>, at: Vec2, side: f32) {
    let (l, t, s) = (Val::Px(at.x), Val::Px(at.y), Val::Px(side));
    if n.left != l || n.top != t || n.width != s {
        n.left = l;
        n.top = t;
        n.width = s;
        n.height = s;
    }
}

/// Кнопка: рамка, подпись, место для нажатия (`hit` пустой — серая и не нажимается).
#[allow(clippy::too_many_arguments)]
fn button(p: &mut ChildSpawnerCommands, fonts: &Fonts, hits: &mut Vec<(Rect, Hit)>, r: Rect, text: &str, hit: Option<Hit>, on: bool, hover: Option<Hit>) {
    let hovered = hit.is_some() && hover == hit;
    let border = if on || hovered { super::ACCENT } else { super::LINE };
    boxed(p, r, super::DARK.with_alpha(0.92), border);
    let color = if hit.is_none() {
        OFF
    } else if on {
        super::ACCENT
    } else {
        Color::WHITE
    };
    label(p, fonts, r.min + Vec2::new(9.0, 5.0), 17.0, text, color);
    if let Some(h) = hit {
        hits.push((r, h));
    }
}

/// Кнопки слева, ползунок пещер, кнопки снизу, список меток.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn panel(
    mut commands: Commands,
    (ui, map, input, fonts): (Res<MapUi>, Res<MapData>, Res<MapInput>, Res<Fonts>),
    (points, rules): (Res<Waypoints>, Res<crate::rules::Rules>),
    mut w: ResMut<WorldView>,
    panel: Query<Entity, With<WorldPanel>>,
    window: Query<&Window, With<PrimaryWindow>>,
) {
    let (Ok(e), Ok(win)) = (panel.single(), window.single()) else {
        return;
    };
    if !ui.open {
        return;
    }
    let size = Vec2::new(win.width(), win.height());
    let rows = list_rows(size.y);
    let hover = input.cursor.and_then(|c| w.hits.iter().rev().find(|z| z.0.contains(c)).map(|z| z.1));
    let key = PanelKey {
        win: size.as_ivec2(),
        night: w.night,
        caves: w.caves,
        cave_y: w.cave_y.round() as i32,
        hostile: w.hostile,
        peaceful: w.peaceful,
        hover,
        revealed: map.layers(),
        list: ui.list,
        scroll: w.scroll,
        points: if ui.list { points.0.iter().map(|q| (q.id, q.name.clone(), q.pos.round().as_ivec3(), q.layer, q.color, q.kind, q.visible)).collect() } else { Vec::new() },
        cheats: rules.cheats,
        confirm: w.confirm > 0.0,
        dragging: w.slider_drag,
    };
    if w.panel_key.as_ref() == Some(&key) {
        return;
    }
    let mut hits = Vec::new();
    commands.entity(e).despawn_children().with_children(|p| {
        // Слева: вид карты и мобы.
        let left = [
            ("День", Hit::Day, !key.night),
            ("Ночь", Hit::Night, key.night),
            ("Пещеры", Hit::Caves, key.caves),
            ("Злые мобы", Hit::Hostile, key.hostile),
            ("Мирные мобы", Hit::Peaceful, key.peaceful),
        ];
        for (i, (text, h, on)) in left.into_iter().enumerate() {
            let a = Vec2::new(LEFT, TOP + STEP * i as f32);
            button(p, &fonts, &mut hits, Rect::from_corners(a, a + Vec2::new(BTN_W, BTN_H)), text, Some(h), on, hover);
        }
        // Ползунок уровня пещер.
        if key.caves {
            let r = slider_rect();
            label(p, &fonts, Vec2::new(LEFT, SLIDER_TOP - 26.0), 15.0, "Уровень пещер", super::GRAY);
            boxed(p, r, super::FIELD, if hover == Some(Hit::Slider) || key.dragging { super::ACCENT } else { super::LINE });
            // Этажи: зелёная риска — открыт, серая — ещё не был.
            for f in 0..mine::FLOORS {
                let y = r.min.y + slider_frac(mine::level_y(f)) * r.height();
                let open = key.revealed.contains(&Layer::Mine(f as u8));
                let tick = Rect::from_corners(Vec2::new(r.max.x + 4.0, y - 1.0), Vec2::new(r.max.x + 14.0, y + 1.0));
                p.spawn((super::rect_node(tick), BackgroundColor(if open { super::ACCENT } else { OFF }), Pickable::IGNORE));
                label(p, &fonts, Vec2::new(r.max.x + 18.0, y - 9.0), 14.0, &format!("{}", f + 1), if open { Color::WHITE } else { OFF });
            }
            let ky = r.min.y + slider_frac(w.cave_y) * r.height();
            let knob = Rect::from_corners(Vec2::new(r.min.x - 3.0, ky - 5.0), Vec2::new(r.max.x + 3.0, ky + 5.0));
            p.spawn((super::rect_node(knob), BackgroundColor(Color::WHITE), Pickable::IGNORE));
            let layer = cave_layer(w.cave_y);
            label(p, &fonts, Vec2::new(LEFT, r.max.y + 8.0), 15.0, &format!("Y {}  {}", key.cave_y, layer.name()), Color::WHITE);
            if !key.revealed.contains(&layer) {
                label(p, &fonts, Vec2::new(LEFT, r.max.y + 28.0), 14.0, "ещё не исследовано", OFF);
            }
            hits.push((r.inflate(4.0), Hit::Slider));
        }
        // Снизу: перерисовать и метки.
        let y = size.y - BAR_BOTTOM + 8.0;
        let redraw = Rect::from_corners(Vec2::new(size.x * 0.5 - 266.0, y), Vec2::new(size.x * 0.5 - 6.0, y + BTN_H));
        let text = if key.confirm { "Точно? Нажми ещё раз" } else { "Перерисовать карту" };
        button(p, &fonts, &mut hits, redraw, text, Some(Hit::Redraw), key.confirm, hover);
        let marks = Rect::from_corners(Vec2::new(size.x * 0.5 + 6.0, y), Vec2::new(size.x * 0.5 + 186.0, y + BTN_H));
        button(p, &fonts, &mut hits, marks, "Метки", Some(Hit::List), key.list, hover);

        // Список меток поверх всего.
        if key.list {
            let r = list_rect(size, points.0.len().clamp(1, rows));
            boxed(p, r, super::DARK, super::LINE);
            hits.push((r, Hit::Panel));
            label(p, &fonts, r.min + Vec2::new(14.0, 12.0), 19.0, &format!("Метки ({})", points.0.len()), Color::WHITE);
            let close = Rect::from_corners(Vec2::new(r.max.x - 44.0, r.min.y + 10.0), Vec2::new(r.max.x - 12.0, r.min.y + 40.0));
            button(p, &fonts, &mut hits, close, "X", Some(Hit::Close), false, hover);
            if !key.cheats {
                label(p, &fonts, Vec2::new(r.max.x - 230.0, r.min.y + 18.0), 13.0, "ТП — только с читами", OFF);
            }
            if points.0.is_empty() {
                label(p, &fonts, r.min + Vec2::new(14.0, 60.0), 16.0, "Меток пока нет. B — метка здесь, ПКМ по карте — где укажешь.", super::GRAY);
            }
            for (i, q) in points.0.iter().skip(key.scroll).take(rows).enumerate() {
                let top = r.min.y + 52.0 + i as f32 * ROW;
                let sw = Rect::from_corners(Vec2::new(r.min.x + 14.0, top + 8.0), Vec2::new(r.min.x + 30.0, top + 24.0));
                let [cr, cg, cb] = q.color;
                p.spawn((super::rect_node(sw), BackgroundColor(Color::srgb_u8(cr, cg, cb)), Pickable::IGNORE));
                let name: String = q.name.chars().take(20).collect();
                label(p, &fonts, Vec2::new(r.min.x + 40.0, top + 6.0), 17.0, &name, if q.visible { Color::WHITE } else { OFF });
                let at = q.pos.round();
                label(p, &fonts, Vec2::new(r.min.x + 250.0, top + 8.0), 14.0, &format!("{} {} {}  {}", at.x, at.y, at.z, q.layer.name()), super::GRAY);
                let b = |x: f32, wd: f32| Rect::from_corners(Vec2::new(r.min.x + x, top + 2.0), Vec2::new(r.min.x + x + wd, top + 2.0 + BTN_H));
                button(p, &fonts, &mut hits, b(420.0, 62.0), "Имя", Some(Hit::Rename(q.id)), false, hover);
                button(p, &fonts, &mut hits, b(488.0, 90.0), "Удалить", deletable(q.kind).then_some(Hit::Delete(q.id)), false, hover);
                button(p, &fonts, &mut hits, b(584.0, 44.0), "ТП", key.cheats.then_some(Hit::Tp(q.id)), false, hover);
            }
            if points.0.len() > rows {
                let shown = format!("{}–{} из {}, колесо — листать", key.scroll + 1, (key.scroll + rows).min(points.0.len()), points.0.len());
                label(p, &fonts, Vec2::new(r.min.x + 14.0, r.max.y - 16.0), 13.0, &shown, OFF);
            }
        }
    });
    w.hits = hits;
    w.panel_key = Some(key);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_never_gets_lost() {
        let b = Some(IRect::new(-10, -20, 30, 40));
        assert_eq!(clamp_center(Vec2::new(500.0, -500.0), b, Vec2::ZERO), Vec2::new(31.0 + MARGIN, -20.0 - MARGIN));
        assert_eq!(clamp_center(Vec2::new(3.0, 4.0), b, Vec2::ZERO), Vec2::new(3.0, 4.0));
        assert_eq!(clamp_center(Vec2::splat(900.0), None, Vec2::splat(5.0)), Vec2::splat(5.0 + MARGIN));
    }

    #[test]
    fn layers_switch_within_list() {
        let l = [Layer::Surface, Layer::Mine(0), Layer::Mine(2)];
        assert_eq!(next_layer(&l, Layer::Mine(0), 1), Layer::Mine(2));
        assert_eq!(next_layer(&l, Layer::Mine(2), 1), Layer::Mine(2));
        assert_eq!(next_layer(&l, Layer::Surface, -1), Layer::Surface);
        assert_eq!(next_layer(&l, Layer::Mine(1), 1), Layer::Surface);
        assert_eq!(next_layer(&[], Layer::Mine(1), 1), Layer::Mine(1));
    }

    #[test]
    fn slider_covers_every_floor() {
        assert_eq!(slider_y(0.0), CAVE_TOP);
        assert_eq!(slider_y(1.0), CAVE_BOTTOM);
        for f in 0..mine::FLOORS {
            let y = mine::level_y(f);
            assert!((slider_y(slider_frac(y)) - y).abs() < 1e-3);
            assert_eq!(cave_layer(y), Layer::Mine(f as u8));
        }
        // Ползунок никогда не даёт поверхность.
        assert_ne!(cave_layer(slider_y(0.0)), Layer::Surface);
    }

    #[test]
    fn caves_button_follows_layer() {
        let mut w = WorldView::default();
        w.set_layer(Layer::Mine(2));
        assert!(w.caves);
        assert_eq!(cave_layer(w.cave_y), Layer::Mine(2));
        w.set_layer(Layer::Surface);
        assert!(!w.caves);
        w.set_cave_y(mine::level_y(1));
        assert_eq!(w.layer, Layer::Mine(1));
    }

    #[test]
    fn night_darkens_but_keeps_void() {
        let mut buf = vec![200, 180, 120, 255, 0, 0, 0, 0];
        night_tint(&mut buf);
        assert!(buf[0] < 200 && buf[1] < 180 && buf[2] < 120);
        assert!(buf[2] > buf[0], "ночью синее");
        assert_eq!(&buf[4..], &[0, 0, 0, 0]);
    }

    #[test]
    fn waypoint_list_fits_window() {
        for h in [480.0, 720.0, 1080.0, 1440.0] {
            let rows = list_rows(h);
            let r = list_rect(Vec2::new(1280.0, h), rows);
            assert!(r.min.y >= BAR_TOP && r.max.y <= h, "{h}");
        }
        assert!(deletable(Kind::Manual) && deletable(Kind::Death) && !deletable(Kind::Base) && !deletable(Kind::Lift));
    }
}
