//! Природа: пальмы (у пляжей и рощами на холмах), кусты, камни (на суше и в воде), трава.
//! Всё расставляется один раз при запуске по шуму и хешу координат, поэтому мир всегда одинаковый.
//! Пальмы, кусты и трава качаются на ветру, трава приминается следом игрока (foliage.wesl).
//! Стволы — круглые препятствия, камни — эллипсоиды: сбоку стена, сверху можно стоять.

pub mod flowers;
pub mod maple;
pub mod models;
pub mod plant;
pub mod rocks;

use crate::player::Player;
use crate::world::terrain::{self, Ground};
use crate::world::{CHUNK, SEA_LEVEL};
use bevy::camera::visibility::VisibilityRange;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use models::Rng;
use std::collections::HashMap;

const PALM_VARIANTS: usize = 8;
const BUSH_VARIANTS: usize = 4;
/// Камни: все формы во всех окрасках, кроме мха; замшелые — отдельно, только для травы.
/// Глыбы (Crag, как у референса) записаны трижды, чтобы попадались чаще остальных.
const ROCK_SHAPES: [models::RockShape; 10] = [
    models::RockShape::Crag,
    models::RockShape::Crag,
    models::RockShape::Crag,
    models::RockShape::Boulder,
    models::RockShape::Pillar,
    models::RockShape::Slab,
    models::RockShape::Jagged,
    models::RockShape::Pile,
    models::RockShape::Shard,
    models::RockShape::Block,
];
const ROCK_COLORS: [models::RockColor; 3] = [
    models::RockColor::Gray,
    models::RockColor::Basalt,
    models::RockColor::Sandstone,
];
/// Сколько вариантов каждой пары «форма + окраска».
const ROCK_COPIES: usize = 2;
const ROCK_PLAIN: usize = ROCK_SHAPES.len() * ROCK_COLORS.len() * ROCK_COPIES;
const ROCK_VARIANTS: usize = ROCK_PLAIN + ROCK_SHAPES.len() * ROCK_COPIES;
/// Большие глыбы из трёх кусков (`models::big_rock`): номера вариантов идут после обычных камней,
/// по `BIG_COPIES` на каждую окраску из `ROCK_COLORS`.
const BIG_COPIES: usize = 4;
const BIG_VARIANTS: usize = ROCK_COLORS.len() * BIG_COPIES;
/// Чёрные камни идут в списке моделей после всех старых: большие, потом обычные, по `BIG_COPIES`.
const BLACK_MODELS: usize = 2 * BIG_VARIANTS;

/// Модели камней: старые окраски, потом чёрные (свой генератор — формы старых миров не меняются).
fn rock_models(rng: &mut Rng, seed: u32) -> Vec<rocks::ChunkRock> {
    let mut list: Vec<rocks::ChunkRock> = [true, false]
        .into_iter()
        .flat_map(|big| ROCK_COLORS.iter().flat_map(move |&c| std::iter::repeat_n((c, big), BIG_COPIES)))
        .map(|(c, big)| rocks::chunk_rock(rng, c, big))
        .collect();
    let mut black = Rng::new(7070 + seed as u64);
    for big in [true, false] {
        for _ in 0..BIG_COPIES {
            list.push(rocks::chunk_rock(&mut black, models::RockColor::Black, big));
        }
    }
    list
}
/// Сколько ударов киркой у каждого куска большой глыбы.
pub const BIG_PIECE_HP: f32 = 5.0;
/// Дальше этого расстояния трава не рисуется (её всё равно не разглядеть в пикселях).
const GRASS_DISTANCE: f32 = 110.0;
/// Вокруг точки появления ничего не растёт.
const SPAWN_CLEAR: f32 = 5.0;
const OBSTACLE_CELL: f32 = 8.0;
/// Сколько секунд трава остаётся примятой после игрока.
const TRAIL_SECS: f32 = 2.5;
const TRAIL_POINTS: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Palm,
    Bush,
    Rock,
}

#[derive(Clone, Copy, Debug)]
pub struct Placed {
    /// Постоянный ключ объекта (`plan_key`): по нему видно, что срублено, даже когда чанк выгружен.
    pub key: u64,
    pub kind: Kind,
    pub variant: usize,
    pub pos: Vec3,
    pub yaw: f32,
    pub scale: f32,
}

// ---------- Что можно сломать ----------

/// Форма объекта для попадания удара.
#[derive(Clone, Copy, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum Body {
    /// Ствол пальмы: от основания вверх на `height`, к верхушке отклоняется на `lean`
    /// (по квадрату доли высоты), радиус от `r0` у земли до `r1` наверху.
    Trunk {
        lean: Vec3,
        height: f32,
        r0: f32,
        r1: f32,
        /// Сколько сегментов-ступенек: верх каждого на 14% шире низа (см. `models::palm`).
        rings: f32,
    },
    /// Камень: эллипсоид с центром в точке объекта, повёрнут вместе с ним,
    /// плюс отдельные куски (у двойных камней и кучек).
    Ellipsoid { radii: Vec3, parts: Parts },
    /// Куст: шар над точкой объекта.
    Sphere { lift: f32, r: f32 },
}

/// Ключ объекта из плана (`Placed::key`): план одинаков для одного зерна, поэтому по ключу видно,
/// что срублено или разбито (для сохранений и выгрузки чанков).
#[derive(Component, Clone, Copy, Debug)]
pub struct PlanIdx(pub u64);

/// Куст с ягодами.
#[derive(Component)]
pub struct BerryBush;

/// Ключ объекта: номер раскладки (`seed` у `scatter`) и клетка её сетки. Не зависит от чанков.
pub fn plan_key(seed: u64, cx: i32, cz: i32) -> u64 {
    (seed << 40) | ((cx as u32 as u64 & 0xF_FFFF) << 20) | (cz as u32 as u64 & 0xF_FFFF)
}

/// Что игрок поменял в природе, пока её чанк выгружен: срубленное и отбитые куски глыб.
/// У загруженных чанков правда в самих объектах, сюда это попадает при выгрузке.
#[derive(Resource, Default, Clone, Debug)]
pub struct NatureEdits {
    pub removed: std::collections::HashSet<u64>,
    pub masks: HashMap<u64, u32>,
}

/// Объекты, которые выгрузил чанк (а не срубили): карта не стирает их со своих клеток.
#[derive(Resource, Default)]
pub struct Unloaded(pub std::collections::HashSet<Entity>);

/// Пальма, камень или куст, по которым можно бить. Запас `hp` от `max_hp` до нуля.
#[derive(Component, Clone, Debug)]
pub struct Solid {
    pub kind: Kind,
    pub body: Body,
    pub obstacle: Option<u32>,
    pub hp: f32,
    pub max_hp: f32,
    /// Окраска камня (номер в `ROCK_PALETTES`).
    pub color: usize,
}

/// Сколько кусков камня помнит `Body`.
pub const MAX_PARTS: usize = 24;

/// Куски камня в координатах объекта (уже с масштабом): центр, полуоси, поворот.
#[derive(Clone, Copy, Debug, Default)]
pub struct Parts {
    pub n: usize,
    pub p: [(Vec3, Vec3, Quat); MAX_PARTS],
}

impl Parts {
    #[allow(dead_code)]
    pub fn new(list: &[(Vec3, Vec3, Quat)], scale: f32) -> Self {
        let mut out = Parts::default();
        for &(c, r, q) in list.iter().take(MAX_PARTS) {
            out.p[out.n] = (c * scale, r * scale, q);
            out.n += 1;
        }
        out
    }

    pub fn iter(&self) -> impl Iterator<Item = &(Vec3, Vec3, Quat)> {
        self.p[..self.n].iter()
    }
}

impl Body {
    /// Центр ствола на высоте `y` и радиус там. `None` — выше или ниже ствола.
    pub fn trunk_at(&self, base: Vec3, y: f32) -> Option<(Vec3, f32)> {
        let Body::Trunk {
            lean,
            height,
            r0,
            r1,
            rings,
        } = *self
        else {
            return None;
        };
        let s = (y - base.y) / height;
        if !(-0.05..=1.0).contains(&s) {
            return None;
        }
        let s = s.max(0.0);
        let c = base + lean * s * s + Vec3::Y * (y - base.y);
        // Радиус настоящей коры: внутри сегмента растёт к его верхней ступеньке.
        let step = 1.0 + models::PALM_STEP * (s * rings).fract();
        Some((c, (r0 + (r1 - r0) * s) * step))
    }

    /// Попадает ли точка внутрь объекта, стоящего в `tf`.
    pub fn contains(&self, tf: &Transform, q: Vec3) -> bool {
        match *self {
            Body::Trunk { .. } => self
                .trunk_at(tf.translation, q.y)
                .is_some_and(|(c, r)| (q - c).xz().length() < r + 0.08),
            Body::Ellipsoid { radii, parts } => {
                let local = tf.rotation.inverse() * (q - tf.translation);
                // Куча глыб — только сами глыбы: общий овал оставался и там, где глыбы уже отбиты.
                // Глыба — коробка со скруглёнными углами (четвёртая степень), а не вписанный в неё овал.
                if parts.n == 0 {
                    return (local / radii).length_squared() < 1.0;
                }
                parts.iter().any(|(c, r, rot)| {
                    let v = (rot.inverse() * (local - *c)) / *r;
                    (v * v).length_squared() < 1.0
                })
            }
            Body::Sphere { lift, r } => q.distance(tf.translation + Vec3::Y * lift) < r,
        }
    }

    /// Грубый радиус охвата от точки объекта: для быстрого отсева дальних.
    pub fn reach(&self) -> f32 {
        match *self {
            Body::Trunk { lean, height, .. } => lean.length() + height,
            Body::Ellipsoid { radii, parts } => parts
                .iter()
                .map(|(c, r, _)| c.length() + r.max_element())
                .fold(radii.max_element(), f32::max),
            Body::Sphere { lift, r } => lift + r,
        }
    }
}

/// Цвета осколков камня по окраскам (серый, базальт, песчаник, мох): светлый и тёмный.
pub const ROCK_PALETTES: [[[f32; 3]; 2]; 5] = [
    [[0.62, 0.62, 0.66], [0.46, 0.46, 0.52]],
    [[0.36, 0.35, 0.40], [0.24, 0.23, 0.28]],
    [[0.84, 0.70, 0.50], [0.66, 0.52, 0.36]],
    [[0.50, 0.56, 0.42], [0.36, 0.50, 0.26]],
    [[0.24, 0.24, 0.29], [0.13, 0.13, 0.16]],
];

/// Окраска чёрных камней Янтарного Леса в `ROCK_PALETTES`: из них падает чернит.
pub const BLACK_ROCK: usize = 4;


// ---------- Препятствия ----------

#[derive(Clone, Copy)]
enum Shape {
    /// Ствол: круг бесконечной высоты, но только для тех, кто выше `below`
    /// (стволы на поверхности не мешают ходить по шахте под ними).
    /// `top` — верх: у мебели на него можно встать и положить (`stand`), у ствола это верхушка
    /// дерева — выше неё можно летать, стены там нет.
    Circle { at: Vec2, r: f32, below: f32, top: f32, stand: bool },
    /// Камень: эллипсоид, повёрнутый вокруг вертикали.
    Ellipsoid { center: Vec3, radii: Vec3, yaw: f32 },
    /// Глыба камня: повёрнутая коробка по её настоящим размерам (без запаса на тело).
    Boulder { center: Vec3, rot: Quat, half: Vec3 },
}

/// Насколько ниже верха мебели ступни ещё считаются на ней.
const ON_TOP: f32 = 0.05;

/// Препятствия по клеткам сетки, чтобы быстро искать ближайшие.
#[derive(Resource, Default)]
pub struct Obstacles {
    cells: HashMap<IVec2, Vec<(u32, Shape)>>,
    next_id: u32,
}

impl Obstacles {
    fn cell(p: Vec2) -> IVec2 {
        (p / OBSTACLE_CELL).floor().as_ivec2()
    }

    /// Добавляет препятствие и возвращает его номер (по нему потом убрать).
    fn add(&mut self, shape: Shape, at: Vec2, reach: f32) -> u32 {
        self.next_id += 1;
        let id = self.next_id;
        self.add_with(id, shape, at, reach);
        id
    }

    /// Ещё одна форма с тем же номером (кусок того же камня).
    fn add_with(&mut self, id: u32, shape: Shape, at: Vec2, reach: f32) {
        // Препятствие кладём во все клетки, которые оно задевает.
        let min = Self::cell(at - Vec2::splat(reach));
        let max = Self::cell(at + Vec2::splat(reach));
        for y in min.y..=max.y {
            for x in min.x..=max.x {
                self.cells
                    .entry(IVec2::new(x, y))
                    .or_default()
                    .push((id, shape));
            }
        }
    }

    /// Клетки вокруг `near`, где может лежать препятствие: прямо по сетке, без перебора всех клеток мира.
    fn around(&mut self, near: Vec2, mut f: impl FnMut(&mut Vec<(u32, Shape)>)) {
        let min = Self::cell(near - Vec2::splat(12.0));
        let max = Self::cell(near + Vec2::splat(12.0));
        for y in min.y..=max.y {
            for x in min.x..=max.x {
                if let Some(v) = self.cells.get_mut(&IVec2::new(x, y)) {
                    f(v);
                }
            }
        }
    }

    /// Круглое препятствие (постройка): игрока выталкивает, как из ствола.
    pub fn add_circle(&mut self, at: Vec2, r: f32) -> u32 {
        self.add_circle_from(at, r, crate::camp::mine::MINE_TOP)
    }

    /// Круг, который мешает только тем, у кого ступни выше `below` (постройка в шахте).
    pub fn add_circle_from(&mut self, at: Vec2, r: f32, below: f32) -> u32 {
        self.add_furniture(at, r, below, f32::INFINITY)
    }

    /// Мебель: круг с высотой от `below` до `top` (мировые Y).
    pub fn add_furniture(&mut self, at: Vec2, r: f32, below: f32, top: f32) -> u32 {
        self.add(Shape::Circle { at, r, below, top, stand: true }, at, r)
    }

    /// Куча (стог): несколько вложенных кругов-ступенек одним номером, `(радиус, верх)`. Над кучей проход
    /// свободен — раньше стог был бесконечным столбом и в полёте над ним игрок упирался в воздух.
    pub fn add_mound(&mut self, at: Vec2, rings: &[(f32, f32)]) -> u32 {
        let below = crate::camp::mine::MINE_TOP;
        self.next_id += 1;
        let id = self.next_id;
        for &(r, top) in rings {
            self.add_with(id, Shape::Circle { at, r, below, top, stand: true }, at, r);
        }
        id
    }

    /// Глыбы подземного камня (центр, полуоси, поворот) одним номером: на низкие встают,
    /// высокие не пускают сквозь себя. Убирать — `remove_all`.
    pub fn add_boulders(&mut self, list: &[(Vec3, Vec3, Quat)]) -> u32 {
        self.next_id += 1;
        let id = self.next_id;
        for part in list {
            add_part(self, id, &Transform::IDENTITY, part);
        }
        id
    }

    /// Убрать препятствие с номером `id` из всех клеток.
    pub fn remove_all(&mut self, id: u32) {
        for v in self.cells.values_mut() {
            v.retain(|(i, _)| *i != id);
        }
    }

    /// Убрать препятствие (дерево срублено, камень разбит). `near` — где оно стояло.
    pub fn remove(&mut self, id: u32, near: Vec2) {
        self.around(near, |v| v.retain(|(i, _)| *i != id));
    }

    /// Опустить камень (под ним выкопали землю).
    pub fn lower(&mut self, id: u32, near: Vec2, dy: f32) {
        self.around(near, |v| {
            for (i, shape) in v.iter_mut() {
                if *i == id
                    && let Shape::Ellipsoid { center, .. } | Shape::Boulder { center, .. } = shape
                {
                    center.y -= dy;
                }
            }
        });
    }

    fn here(&self, p: Vec2) -> impl Iterator<Item = &Shape> {
        self.cells
            .get(&Self::cell(p))
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .map(|(_, s)| s)
    }

    /// Выталкивает круг игрока (центр `p`, радиус `r`) из стволов.
    pub fn push_out(&self, p: Vec2, r: f32) -> Vec2 {
        self.push_circles(p, r, None)
    }

    /// Как `push_out`, но только круги, которые действуют на высоте ступней `feet`.
    /// Над мебелью (ступни не ниже её верха) проход свободен.
    pub fn push_out_at(&self, p: Vec2, r: f32, feet: f32) -> Vec2 {
        self.push_circles(p, r, Some(feet))
    }

    /// Точка внутри мебели или стога (круг с конечной высотой): на них ставят постройки (правки 2026-12-12c).
    pub fn furniture_at(&self, p: Vec3) -> bool {
        self.here(p.xz()).any(|s| matches!(*s, Shape::Circle { at, r, below, top, stand: true } if top.is_finite() && p.y < top && p.y > below && p.xz().distance(at) < r))
    }

    /// Верх мебели под ступнями (с запасом `r` по краю, как у `push_out_at`).
    pub fn furniture_top(&self, p: Vec2, r: f32, feet: f32) -> Option<f32> {
        self.here(p)
            .filter_map(|s| match *s {
                Shape::Circle { at, r: cr, top, stand: true, .. } if top.is_finite() && feet >= top - ON_TOP && p.distance(at) < cr + r => Some(top),
                _ => None,
            })
            .reduce(f32::max)
    }

    fn push_circles(&self, p: Vec2, r: f32, feet: Option<f32>) -> Vec2 {
        let mut p = p;
        for s in self.here(p) {
            if let Shape::Circle { at, r: cr, below, top, .. } = *s
                && feet.is_none_or(|f| f > below && f < top - ON_TOP)
            {
                let d = p - at;
                let min = cr + r;
                if d.length() < min {
                    p = at + d.normalize_or(Vec2::X) * min;
                }
            }
        }
        p
    }

    /// Высота верха камня в точке (если над ней есть камень).
    pub fn rock_top(&self, p: Vec2) -> Option<f32> {
        self.rock_top_at(p, None)
    }

    /// Как `rock_top`, но только камни на уровне тела (низ не выше головы над `feet`; не поверхность над шахтой и не шахта под ней).
    pub fn rock_top_at(&self, p: Vec2, feet: Option<f32>) -> Option<f32> {
        let mut top: Option<f32> = None;
        for s in self.here(p) {
            if let Shape::Boulder { center, rot, half } = *s
                && let Some((lo, hi)) = boulder_span(center, rot, half, p)
                && feet.is_none_or(|f| lo < f + 1.8 && hi > f - 4.0)
            {
                top = Some(top.map_or(hi, |t: f32| t.max(hi)));
            }
            if let Shape::Ellipsoid { center, radii, yaw } = *s
                // Камень выше головы (выступ руды в своде шахты) не мешает: раньше он был
                // «невидимой стеной» посреди хода.
                && feet.is_none_or(|f| center.y - radii.y < f + 1.8 && center.y + radii.y > f - 4.0)
            {
                let local = Vec2::from_angle(-yaw).rotate(p - center.xz());
                let q = (local.x / radii.x).powi(2) + (local.y / radii.z).powi(2);
                if q < 1.0 {
                    let h = center.y + radii.y * (1.0 - q).sqrt();
                    top = Some(top.map_or(h, |t: f32| t.max(h)));
                }
            }
        }
        top
    }

    /// Не пускает ли камень тело радиуса `r` в точку `p`: он выше шага `step` над ступнями `feet`.
    /// Глыбы — с запасом на тело (раньше мешала только середина, и игрок входил в камень лицом).
    pub fn rock_wall(&self, p: Vec2, r: f32, feet: f32, step: f32) -> bool {
        self.here(p).any(|s| match *s {
            Shape::Boulder { center, rot, half } => boulder_span(center, rot, half + r, p).is_some_and(|(lo, hi)| lo + r < feet + 1.8 && hi - r > feet + step),
            Shape::Ellipsoid { center, radii, yaw } if center.y - radii.y < feet + 1.8 => {
                let local = Vec2::from_angle(-yaw).rotate(p - center.xz());
                let q = (local.x / radii.x).powi(2) + (local.y / radii.z).powi(2);
                q < 1.0 && center.y + radii.y * (1.0 - q).sqrt() > feet + step
            }
            _ => false,
        })
    }
}

/// Низ и верх повёрнутой коробки на вертикали через точку `p` (`None` — мимо).
fn boulder_span(center: Vec3, rot: Quat, half: Vec3, p: Vec2) -> Option<(f32, f32)> {
    let inv = rot.inverse();
    let (o, d) = (inv * Vec3::new(p.x - center.x, 0.0, p.y - center.z), inv * Vec3::Y);
    let (mut lo, mut hi) = (f32::MIN, f32::MAX);
    for k in 0..3 {
        if d[k].abs() < 1e-5 {
            if o[k].abs() > half[k] {
                return None;
            }
            continue;
        }
        let (a, b) = ((-half[k] - o[k]) / d[k], (half[k] - o[k]) / d[k]);
        lo = lo.max(a.min(b));
        hi = hi.min(a.max(b));
    }
    (lo < hi).then_some((center.y + lo, center.y + hi))
}

// ---------- Ветер и следы ----------

#[derive(ShaderType, Clone, Default, Debug)]
struct Trail {
    points: [Vec4; TRAIL_POINTS],
}

/// Добавка к StandardMaterial: вершинный шейдер ветра и приминания.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug, Default)]
pub struct Foliage {
    #[uniform(100)]
    wind: Vec4,
    #[uniform(101)]
    trail: Trail,
}

impl MaterialExtension for Foliage {
    fn vertex_shader() -> ShaderRef {
        "shaders/foliage.wesl".into()
    }
    /// Свет стандартный, плюс метка в альфе: вдали пиксельный фильтр не обводит листву.
    fn fragment_shader() -> ShaderRef {
        "shaders/foliage.wesl".into()
    }
    /// Растительность движется в вершинном шейдере, в depth prepass она бы стояла на месте.
    fn enable_prepass() -> bool {
        false
    }
    /// Пальмы и камни отбрасывают тень (как у референса). Трава и кораллы — нет (`NotShadowCaster`).
    /// В тени листья не качаются: обычный вершинный шейдер, разница незаметна.
    fn enable_shadows() -> bool {
        true
    }
}

pub type FoliageMaterial = ExtendedMaterial<StandardMaterial, Foliage>;

/// Настройки ветра.
#[derive(Resource)]
pub struct Wind {
    pub direction: Vec2,
    pub strength: f32,
    /// Как часто качается, рад/с.
    pub frequency: f32,
}

impl Default for Wind {
    fn default() -> Self {
        Self {
            direction: Vec2::new(0.8, 0.6),
            strength: 1.0,
            frequency: 1.3,
        }
    }
}

/// Где недавно прошёл игрок: (точка, сила 1..0).
#[derive(Resource, Default)]
struct GrassTrail {
    points: Vec<(Vec2, f32)>,
}

#[derive(Resource)]
struct FoliageHandles(Vec<Handle<FoliageMaterial>>);

/// Ещё материалы с шейдером ветра из других модулей (крестик на стволе): ветер в них
/// пишется вместе с `FoliageHandles`. Во втором списке — те, что приминаются под ногами, как трава.
#[derive(Resource, Default)]
pub struct WindDriven(pub Vec<Handle<FoliageMaterial>>, pub Vec<Handle<FoliageMaterial>>);

/// Номер материала травы в `FoliageHandles` (только ему нужны следы игрока).
const GRASS_HANDLE: usize = 2;

pub struct NaturePlugin;

impl Plugin for NaturePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<FoliageMaterial>::default())
            .init_resource::<Obstacles>()
            .init_resource::<Wind>()
            .init_resource::<GrassTrail>()
            .init_resource::<WindDriven>()
            .init_resource::<GrassCuts>()
            .init_resource::<NatureEdits>()
            .init_resource::<Unloaded>()
            .add_message::<CutGrass>()
            .add_message::<RegrowGrass>()
            .add_systems(Startup, spawn_nature)
            .init_resource::<RockModels>()
            .add_systems(Update, (update_foliage, (rebuild_grass, crate::world::brooks::mow_reeds).chain(), sync_pieces))
            .add_plugins(flowers::FlowersPlugin);
    }
}

// ---------- Расстановка ----------

fn cell_rng(x: i32, z: i32, seed: u64) -> Rng {
    let h = (x as i64 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (z as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ seed.wrapping_mul(0x1656_67B1_9E37_79F9)
        ^ (terrain::world_seed() as u64).wrapping_mul(0xD6E8_FEB8_6659_FD93);
    Rng::new(h)
}

/// Прямоугольник мира [min, max) по x и z, в котором ищем объекты плана.
#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub min: Vec2,
    pub max: Vec2,
}

impl Area {
    pub fn chunk(c: IVec2) -> Self {
        let min = (c * CHUNK).as_vec2();
        Self { min, max: min + Vec2::splat(CHUNK as f32) }
    }

    fn grow(self, d: f32) -> Self {
        Self { min: self.min - Vec2::splat(d), max: self.max + Vec2::splat(d) }
    }

    fn has(&self, p: Vec2) -> bool {
        p.cmpge(self.min).all() && p.cmplt(self.max).all()
    }

    /// Клетки сетки с шагом `step`, где точка с долей клетки от `lo` до `hi` может попасть в область,
    /// внутри мира (клетки от -n до n-1).
    fn cells(&self, step: f32, lo: f32, hi: f32, n: i32) -> (IVec2, IVec2) {
        let a = ((self.min / step) - Vec2::splat(hi)).floor().as_ivec2().max(IVec2::splat(-n));
        let b = ((self.max / step) - Vec2::splat(lo)).ceil().as_ivec2().min(IVec2::splat(n - 1));
        (a, b)
    }
}

/// Половина мира, по которой строился план до подгрузки чанков (старые сохранения хранят номера в нём).
const LEGACY_HALF: f32 = 256.0;

/// Расставляет объекты одного вида по сетке с шагом `step`: в каждой клетке не больше одного.
/// Берутся только точки внутри `area`, порядок — по рядам сетки (как в старом плане на весь мир).
fn scatter(
    out: &mut Vec<Placed>,
    kind: Kind,
    step: f32,
    seed: u64,
    area: Area,
    chance: impl Fn(f32, f32, Ground) -> f32,
) {
    let half = crate::world::world_half_size() - 3.0;
    let n = (half / step) as i32;
    let variants = match kind {
        Kind::Palm => PALM_VARIANTS,
        Kind::Bush => BUSH_VARIANTS,
        Kind::Rock => ROCK_VARIANTS,
    };
    let (a, b) = area.cells(step, 0.0, 1.0, n);
    for cz in a.y..=b.y {
        for cx in a.x..=b.x {
            let mut rng = cell_rng(cx, cz, seed);
            let x = (cx as f32 + rng.next()) * step;
            let z = (cz as f32 + rng.next()) * step;
            if !area.has(Vec2::new(x, z)) || x * x + z * z < SPAWN_CLEAR * SPAWN_CLEAR {
                continue;
            }
            let ground = terrain::ground_at(x, z);
            if rng.next() >= chance(x, z, ground) {
                continue;
            }
            let mut scale = rng.range(0.85, 1.2);
            if kind == Kind::Rock {
                // Камни крупные, на пляже и в воде — целые скалы.
                scale = match ground {
                    Ground::Sand | Ground::Underwater => rng.range(1.4, 3.2),
                    _ => rng.range(1.0, 2.2),
                };
            }
            let sink = if kind == Kind::Rock { 0.3 * scale } else { 0.1 };
            // Замшелые камни (последние варианты) только в траве.
            let pick = if kind == Kind::Rock && ground != Ground::Grass {
                ROCK_PLAIN
            } else {
                variants
            };
            out.push(Placed {
                key: plan_key(seed, cx, cz),
                kind,
                variant: (rng.next() * pick as f32) as usize % pick,
                pos: Vec3::new(x, terrain::surface_y(x, z) - sink, z),
                yaw: rng.range(0.0, std::f32::consts::TAU),
                scale,
            });
        }
    }
}

/// Клёны Янтарного Леса: вид `Kind::Palm` (всё «деревянное» у них общее с пальмами),
/// номера вариантов после пальм (`is_maple`). Форма выбирается по весам `maple::FORM_WEIGHTS`.
fn maples(out: &mut Vec<Placed>, area: Area) {
    let step = 6.0;
    let half = crate::world::world_half_size() - 3.0;
    let n = (half / step) as i32;
    let (a, b) = area.cells(step, 0.0, 1.0, n);
    for cz in a.y..=b.y {
        for cx in a.x..=b.x {
            let mut rng = cell_rng(cx, cz, MAPLE_SEED);
            let x = (cx as f32 + rng.next()) * step;
            let z = (cz as f32 + rng.next()) * step;
            if !area.has(Vec2::new(x, z)) {
                continue;
            }
            let amber = terrain::amber_weight(x, z);
            // У речек и прудов клёнов нет: ствол не встанет в воду.
            if amber <= 0.0 || terrain::ground_at(x, z) != Ground::Grass || crate::world::brooks::shore(x, z) > 0.0 {
                continue;
            }
            // Рощи гуще, между ними поляны.
            let grove = terrain::fbm(x * 0.012, z * 0.012, 3, 613);
            let chance = amber * if grove > 0.5 { 0.62 } else { 0.22 };
            if rng.next() >= chance {
                continue;
            }
            let scale = rng.range(0.85, 1.15);
            let form = maple::pick_form(rng.next());
            let copy = (rng.next() * maple::COPIES as f32) as usize % maple::COPIES;
            out.push(Placed {
                key: plan_key(MAPLE_SEED, cx, cz),
                kind: Kind::Palm,
                variant: PALM_VARIANTS + form * maple::COPIES + copy,
                pos: Vec3::new(x, terrain::surface_y(x, z) - 0.1, z),
                yaw: rng.range(0.0, std::f32::consts::TAU),
                scale,
            });
        }
    }
}

/// `Solid::color` у клёна (у пальмы 0): по нему рубка отличает клён (щепки, листья, будущие кленовые доски).
pub const MAPLE_COLOR: usize = 1;

/// Номер раскладки клёнов (для `plan_key`).
const MAPLE_SEED: u64 = 12;

/// Это клён, а не пальма (по номеру варианта из плана).
pub fn is_maple(variant: usize) -> bool {
    variant >= PALM_VARIANTS
}

/// Пальмы, кусты и камни на суше в области (по ним большие глыбы проверяют, свободно ли место).
fn plan_common(out: &mut Vec<Placed>, area: Area) {
    let sea = SEA_LEVEL as f32;
    // Пальмы: вдоль пляжей и рощами на холмах.
    // В Дюнах ничего не растёт: только камни и валуны.
    let alive = |x: f32, z: f32| 1.0 - terrain::dune_weight(x, z);
    // В Янтарном Лесу вместо пальм клёны (`maples`).
    scatter(out, Kind::Palm, 3.5, 11, area, |x, z, g| {
        let h = terrain::surface_y(x, z);
        let grove = terrain::fbm(x * 0.015, z * 0.015, 3, 91);
        alive(x, z) * (1.0 - terrain::amber_weight(x, z)) * match g {
            Ground::Sand if h > sea + 1.0 => 0.09,
            Ground::Grass if h < sea + 6.0 => 0.06,
            Ground::Grass if grove > 0.52 => 0.28,
            Ground::Grass => 0.025,
            _ => 0.0,
        }
    });
    scatter(out, Kind::Bush, 3.0, 33, area, |x, z, g| {
        if g == Ground::Grass { 0.05 * alive(x, z) * (1.0 - terrain::amber_weight(x, z)) } else { 0.0 }
    });
    // Камни: в мелкой воде, на пляже, на склонах и в траве.
    scatter(out, Kind::Rock, 5.0, 44, area, |x, z, g| match g {
        Ground::Underwater if terrain::surface_y(x, z) > sea - 3.0 => 0.04,
        Ground::Sand => 0.03,
        Ground::Cliff => 0.1,
        Ground::Grass => 0.015,
        _ => 0.0,
    });
    // Клёны в конце: старый мир их не содержит, номера старых сохранений (`legacy_plan`) не сдвигаются.
    maples(out, area);
}

/// Где что растёт в области. Чистая функция от координат: тестируется без игры.
/// Порядок как в старом плане на весь мир: виды по очереди, внутри вида по рядам сетки.
pub fn plan_area(area: Area) -> Vec<Placed> {
    // Тестовый мир — голая платформа.
    if crate::testworld::active() {
        return Vec::new();
    }
    // Мир патча: природа только в окнах, из настоящего мира 1.
    if matches!(crate::patchworld::at(area.min.x, area.min.y), crate::patchworld::At::Platform | crate::patchworld::At::Window(_)) {
        return crate::patchworld::plan_area(area);
    }
    let sea = SEA_LEVEL as f32;
    // Глыбы не ближе 5 м к другим объектам, в том числе из соседних чанков.
    let mut near = Vec::new();
    plan_common(&mut near, area.grow(BIG_CLEAR));
    let mut out: Vec<Placed> = near.iter().copied().filter(|p| area.has(p.pos.xz())).collect();
    big_rocks(&mut out, &near, area);
    // Камни на глубоком дне — в самом конце плана.
    scatter(&mut out, Kind::Rock, 6.0, 45, area, |x, z, g| match g {
        Ground::Underwater if terrain::surface_y(x, z) < sea - 3.0 => 0.06,
        _ => 0.0,
    });
    out
}

/// План чанка: всё, что стоит внутри него.
pub fn plan_chunk(c: IVec2) -> Vec<Placed> {
    plan_area(Area::chunk(c))
}

/// План на весь старый мир 512 м сразу (для тестов: на 4 км это слишком долго).
#[cfg(test)]
pub fn plan() -> Vec<Placed> {
    let h = LEGACY_HALF;
    plan_area(Area { min: Vec2::splat(-h), max: Vec2::splat(h) })
}

/// План на весь старый мир 512 м по старым номерам: только чтобы перевести номера старых сохранений в ключи.
pub fn legacy_plan() -> Vec<Placed> {
    let h = LEGACY_HALF.min(crate::world::world_half_size());
    plan_area(Area { min: Vec2::splat(-h), max: Vec2::splat(h) })
}

/// Глыба не ближе этого к другим объектам.
const BIG_CLEAR: f32 = 5.0;

/// Большие глыбы: редко, на суше, не ближе 5 м к другим объектам (`near`).
fn big_rocks(out: &mut Vec<Placed>, near: &[Placed], area: Area) {
    let step = 18.0;
    let half = crate::world::world_half_size() - 8.0;
    let n = (half / step) as i32;
    let (a, b) = area.cells(step, 0.2, 0.8, n);
    for cz in a.y..=b.y {
        for cx in a.x..=b.x {
            let mut rng = cell_rng(cx, cz, 77);
            let x = (cx as f32 + 0.2 + rng.next() * 0.6) * step;
            let z = (cz as f32 + 0.2 + rng.next() * 0.6) * step;
            if !area.has(Vec2::new(x, z)) || x * x + z * z < 12.0 * 12.0 {
                continue;
            }
            let chance = match terrain::ground_at(x, z) {
                Ground::Grass => 0.22,
                Ground::Cliff => 0.2,
                Ground::Sand => 0.08,
                _ => 0.0,
            };
            if rng.next() >= chance {
                continue;
            }
            let at = Vec2::new(x, z);
            if near.iter().any(|o| o.pos.xz().distance_squared(at) < BIG_CLEAR * BIG_CLEAR) {
                continue;
            }
            let scale = rng.range(1.0, 1.35);
            out.push(Placed {
                key: plan_key(77, cx, cz),
                kind: Kind::Rock,
                variant: ROCK_VARIANTS + (rng.next() * BIG_VARIANTS as f32) as usize % BIG_VARIANTS,
                pos: Vec3::new(x, terrain::surface_y(x, z) - 0.35 * scale, z),
                yaw: rng.range(0.0, std::f32::consts::TAU),
                scale,
            });
        }
    }
}

/// Кусок камня держит игрока: эллипсоид с охватом по горизонтали.
pub fn add_part(obstacles: &mut Obstacles, id: u32, tf: &Transform, (c, r, q): &(Vec3, Vec3, Quat)) {
    let center = tf.translation + tf.rotation * *c;
    let yaw = tf.rotation.to_euler(EulerRot::YXZ).0;
    // Наклон куска не учитываем: берём охват по горизонтали.
    let tilt = (*q * Vec3::Y).y.abs().clamp(0.4, 1.0);
    let r = Vec3::new(r.x.max(r.y * (1.0 - tilt)), r.y * tilt.max(0.6), r.z.max(r.y * (1.0 - tilt)));
    obstacles.add_with(id, Shape::Ellipsoid { center, radii: r, yaw: -yaw }, center.xz(), r.x.max(r.z));
}

/// Доля коробки глыбы, которую занимает камень: углы у неё сколоты (`rocks::boulder_half`).
const CHUNK_FILL: f32 = 0.9;
/// Запас на тело игрока у глыб: и в клетки соседей препятствие кладётся с ним.
const CHUNK_BODY: f32 = 0.35;

/// Глыба камня держит игрока своей настоящей формой.
fn add_chunk(obstacles: &mut Obstacles, id: u32, tf: &Transform, (c, r, q): &(Vec3, Vec3, Quat)) {
    let center = tf.translation + tf.rotation * *c;
    let half = *r * CHUNK_FILL;
    obstacles.add_with(id, Shape::Boulder { center, rot: tf.rotation * *q, half }, center.xz(), half.length() + CHUNK_BODY);
}

/// Модели камней из глыб (`rocks::chunk_rock`) по номеру варианта.
#[derive(Resource, Default)]
pub struct RockModels(pub Vec<rocks::ChunkRock>);

/// Какие глыбы камня ещё на месте (бит i — глыба i).
/// Рудный выступ шахты: кирка не даёт с него камня, а выбитый он отдаёт кристалл
/// (`ChunkBroken` с `ore: true`, убирает и роняет кристалл `camp::underground::ore_drops`).
#[derive(Component)]
pub struct OreOutcrop;

#[derive(Component, Clone, Copy, Debug)]
pub struct Pieces {
    pub mask: u32,
    /// Сколько ударов киркой до следующего отлома.
    pub each: f32,
    /// Сколько глыб отлетает за раз.
    pub per: u32,
    pub variant: usize,
    /// Маска целого камня.
    pub full: u32,
}

impl Pieces {
    pub fn left(&self) -> u32 {
        self.mask.count_ones()
    }

    /// Сколько ещё отломов осталось.
    pub fn groups(&self) -> u32 {
        self.left().div_ceil(self.per)
    }
}

/// Глыбы как куски тела: для попаданий и препятствий (с масштабом).
pub fn chunk_parts(rock: &rocks::ChunkRock, mask: u32, scale: f32) -> Parts {
    let mut out = Parts::default();
    for (i, c) in rock.chunks.iter().enumerate() {
        if mask & (1 << i) != 0 && out.n < MAX_PARTS {
            out.p[out.n] = (c.center * scale, c.half * scale, c.rot);
            out.n += 1;
        }
    }
    out
}

/// Отбитые глыбы: новый меш, куски для попаданий и препятствия, запас ударов.
fn sync_pieces(
    mut commands: Commands,
    models: Res<RockModels>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut obstacles: ResMut<Obstacles>,
    mut q: Query<(Entity, &mut Solid, &Transform, &Pieces), Changed<Pieces>>,
) {
    for (e, mut sd, tf, pc) in &mut q {
        if pc.mask == 0 {
            continue;
        }
        let Some(model) = models.0.get(pc.variant) else {
            continue;
        };
        if pc.mask != model.full_mask() {
            commands.entity(e).insert(Mesh3d(meshes.add(rocks::mesh(model, pc.mask))));
        }
        let parts = chunk_parts(model, pc.mask, tf.scale.x);
        if let Body::Ellipsoid { parts: p, .. } = &mut sd.body {
            *p = parts;
        }
        if let Some(id) = sd.obstacle {
            obstacles.remove(id, tf.translation.xz());
            for part in parts.iter() {
                add_chunk(&mut obstacles, id, tf, part);
            }
        }
        sd.hp = sd.hp.min(pc.each * pc.groups() as f32);
    }
}

pub fn foliage(base: StandardMaterial) -> FoliageMaterial {
    ExtendedMaterial {
        base,
        extension: Foliage::default(),
    }
}

pub fn spawn_nature(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut foliage_mats: ResMut<Assets<FoliageMaterial>>,
) {
    // Водоросли растут только там, где правда есть вода: маска моря нужна до травы.
    crate::water::refresh_sea();
    let solid = StandardMaterial {
        perceptual_roughness: 0.95,
        reflectance: 0.05,
        ..default()
    };
    let cutout = |tex: Handle<Image>| StandardMaterial {
        base_color_texture: Some(tex),
        alpha_mode: AlphaMode::Mask(0.5),
        cull_mode: None,
        double_sided: true,
        perceptual_roughness: 0.9,
        reflectance: 0.05,
        ..default()
    };
    let trunk_mat = foliage_mats.add(foliage(solid.clone()));
    // Ягоды глянцевые, как рыба.
    let berry_mat = foliage_mats.add(foliage(StandardMaterial { perceptual_roughness: 0.35, reflectance: 0.5, ..solid.clone() }));
    let bark_mat = foliage_mats.add(foliage(StandardMaterial {
        base_color_texture: Some(images.add(models::palm_bark_texture())),
        ..solid.clone()
    }));
    let leaf_mat = foliage_mats.add(foliage(cutout(images.add(models::palm_leaf_texture()))));
    // Кора клёна: вертикальные пластины с бороздами (`maple::bark_texture`).
    let maple_bark_mat = foliage_mats.add(foliage(StandardMaterial {
        base_color_texture: Some(images.add(maple::bark_texture())),
        ..solid.clone()
    }));
    // У травы нормаль вверх у обеих сторон: без double_sided изнанка не переворачивает её вниз и не чернеет.
    let grass_mat = foliage_mats.add(foliage(StandardMaterial {
        double_sided: false,
        ..cutout(images.add(models::grass_texture()))
    }));
    let rock_tex = images.add(rocks::texture());
    let rock_mat = materials.add(StandardMaterial {
        base_color_texture: Some(rock_tex),
        perceptual_roughness: 0.85,
        reflectance: 0.1,
        ..default()
    });
    commands.insert_resource(FoliageHandles(vec![
        trunk_mat.clone(),
        leaf_mat.clone(),
        grass_mat.clone(),
        bark_mat.clone(),
    ]));

    // Варианты моделей: каждая используется много раз, видеокарта рисует их пачкой.
    // Формы пальм, кустов и камней тоже свои в каждом мире.
    let mut rng = Rng::new(2026 + terrain::world_seed() as u64);
    let palms: Vec<(Handle<Mesh>, Handle<Mesh>, Vec3, f32)> = (0..PALM_VARIANTS)
        .map(|_| {
            let p = models::palm(&mut rng);
            (meshes.add(p.trunk), meshes.add(p.leaves), p.lean, p.height)
        })
        .collect();
    // Клёны — своим генератором: общий `rng` дальше даёт формы камней старых миров.
    let mut maple_rng = Rng::new(4242 + terrain::world_seed() as u64);
    let maples = (0..maple::VARIANTS)
        .map(|v| {
            let m = maple::maple(&mut maple_rng, v / maple::COPIES);
            MapleKit { trunk: meshes.add(m.trunk), leaves: meshes.add(m.leaves), height: m.height, r0: m.r0, r1: m.r1, hp: m.hp }
        })
        .collect();
    let bush_meshes: Vec<_> = (0..BUSH_VARIANTS).map(|_| models::bush(&mut rng)).collect();
    let berries: Vec<_> = bush_meshes.iter().enumerate().map(|(k, m)| meshes.add(models::berries(m, k as u64))).collect();
    let bushes: Vec<_> = bush_meshes.into_iter().map(|m| meshes.add(m)).collect();
    // Старые гладкие камни больше не ставятся, но их случайные числа берутся по-прежнему:
    // иначе формы глыб ниже в старых мирах стали бы другими.
    let colors = ROCK_COLORS.iter().chain([&models::RockColor::Mossy]);
    for &color in colors {
        for &shape in &ROCK_SHAPES {
            for _ in 0..ROCK_COPIES {
                let _ = models::rock(&mut rng, shape, color);
            }
        }
    }

    // Камни из глыб (`rocks`): сначала большие (BIG_VARIANTS), потом обычные, по окраскам.
    let models_list = rock_models(&mut rng, terrain::world_seed());
    let full: Vec<Handle<Mesh>> = models_list.iter().map(|r| meshes.add(rocks::mesh(r, r.full_mask()))).collect();
    commands.insert_resource(RockModels(models_list.clone()));
    commands.insert_resource(NatureKit {
        palms,
        maples,
        bushes,
        berries,
        berry_mat,
        models_list,
        full,
        rock_mat,
        bark_mat,
        leaf_mat,
        maple_bark_mat,
        trunk_mat: trunk_mat.clone(),
    });
    commands.insert_resource(NatureMats { grass: grass_mat.clone() });
}

/// Модель клёна одного варианта.
struct MapleKit {
    trunk: Handle<Mesh>,
    leaves: Handle<Mesh>,
    height: f32,
    r0: f32,
    r1: f32,
    hp: f32,
}

/// Модели и материалы природы: готовятся один раз на мир, чанки берут их при подгрузке.
#[derive(Resource)]
pub struct NatureKit {
    palms: Vec<(Handle<Mesh>, Handle<Mesh>, Vec3, f32)>,
    maples: Vec<MapleKit>,
    bushes: Vec<Handle<Mesh>>,
    berries: Vec<Handle<Mesh>>,
    berry_mat: Handle<FoliageMaterial>,
    models_list: Vec<rocks::ChunkRock>,
    full: Vec<Handle<Mesh>>,
    rock_mat: Handle<StandardMaterial>,
    bark_mat: Handle<FoliageMaterial>,
    leaf_mat: Handle<FoliageMaterial>,
    maple_bark_mat: Handle<FoliageMaterial>,
    trunk_mat: Handle<FoliageMaterial>,
}

impl NatureKit {
    /// Материал камней поверхности (рудные камни суши выглядят так же).
    pub fn rock_material(&self) -> Handle<StandardMaterial> {
        self.rock_mat.clone()
    }

    /// Набор с пустыми моделями: для тестов подгрузки без видеокарты.
    #[cfg(test)]
    pub fn for_test() -> Self {
        let mut rng = Rng::new(2026);
        let models_list = rock_models(&mut rng, 0);
        let palms = (0..PALM_VARIANTS).map(|_| (Handle::default(), Handle::default(), Vec3::Y, 6.0)).collect();
        let maples = (0..maple::VARIANTS)
            .map(|_| MapleKit { trunk: Handle::default(), leaves: Handle::default(), height: 8.0, r0: 0.4, r1: 0.2, hp: 1.5 })
            .collect();
        Self {
            palms,
            maples,
            bushes: vec![Handle::default(); BUSH_VARIANTS],
            berries: vec![Handle::default(); BUSH_VARIANTS],
            berry_mat: Handle::default(),
            full: vec![Handle::default(); models_list.len()],
            models_list,
            rock_mat: Handle::default(),
            bark_mat: Handle::default(),
            leaf_mat: Handle::default(),
            maple_bark_mat: Handle::default(),
            trunk_mat: Handle::default(),
        }
    }
}

/// Ставит в мир объект плана. Срубленное (`edits`) не ставит, у глыб возвращает отбитые куски.
/// Объект получает `ChunkOf`, чтобы выгрузиться вместе с чанком.
pub fn spawn_placed(
    commands: &mut Commands,
    kit: &NatureKit,
    obstacles: &mut Obstacles,
    edits: &NatureEdits,
    chunk: IVec2,
    p: &Placed,
) -> Option<Entity> {
    if edits.removed.contains(&p.key) {
        return None;
    }
    let e = spawn_one(commands, kit, obstacles, p)?;
    let mut ec = commands.entity(e);
    ec.insert(crate::world::ChunkOf(chunk));
    if let Some(&m) = edits.masks.get(&p.key) {
        ec.queue(move |mut w: EntityWorldMut| {
            if let Some(mut pc) = w.get_mut::<Pieces>()
                && m != 0
            {
                pc.mask = m & pc.full;
            }
        });
    }
    Some(e)
}

fn spawn_one(commands: &mut Commands, kit: &NatureKit, obstacles: &mut Obstacles, p: &Placed) -> Option<Entity> {
    // Площадка лагеря и тропинка свободны (номер в плане сохраняется, чтобы не сдвинуть остальные).
    if crate::camp::layout::keep_clear(p.pos.x, p.pos.z) || crate::structures::sites::keep_clear(p.pos.x, p.pos.z) {
        return None;
    }
    let idx = PlanIdx(p.key);
    let tf = Transform::from_translation(p.pos)
        .with_rotation(Quat::from_rotation_y(p.yaw))
        .with_scale(Vec3::splat(p.scale));
    // Все камни — зазубренные глыбы из кусков (просьба пользователя: гладких «овалов» нет).
    // Обычные камни — те же глыбы меньше и с меньшим запасом ударов на кусок.
    if p.kind == Kind::Rock {
        let color = (p.variant % ROCK_VARIANTS / (ROCK_SHAPES.len() * ROCK_COPIES)).min(ROCK_COLORS.len() - 1);
        let (v, scale, pos, each, per) = if p.variant >= ROCK_VARIANTS {
            (p.variant - ROCK_VARIANTS, p.scale, p.pos, BIG_PIECE_HP, 3)
        } else {
            // Обычный камень: меньше, сидит мельче (раньше был просто «овал»).
            let scale = (p.scale * 0.55).clamp(0.55, 1.5);
            let pos = p.pos + Vec3::Y * (0.3 * p.scale - 0.25 * scale);
            (BIG_VARIANTS + color * BIG_COPIES + p.variant % BIG_COPIES, scale, pos, 2.0, 2)
        };
        // В Янтарном Лесу все камни чёрные (чернит): та же раскладка, другая модель.
        let black = terrain::amber_weight(p.pos.x, p.pos.z) > 0.5;
        let v = if black { BLACK_MODELS + usize::from(v >= BIG_VARIANTS) * BIG_COPIES + v % BIG_COPIES } else { v };
        let model = &kit.models_list[v];
        let tf = tf.with_translation(pos).with_scale(Vec3::splat(scale));
        let parts = chunk_parts(model, model.full_mask(), scale);
        let core = parts.p[0].1;
        // Препятствия — сами глыбы (их добавит `sync_pieces` сразу после появления).
        let id = obstacles.add(
            Shape::Ellipsoid { center: pos, radii: core * 0.8, yaw: -p.yaw },
            pos.xz(),
            core.x.max(core.z),
        );
        let groups = model.chunks.len().div_ceil(per as usize) as f32;
        let hp = each * groups;
        let e = commands.spawn((
            idx,
            Mesh3d(kit.full[v].clone()),
            MeshMaterial3d(kit.rock_mat.clone()),
            tf,
            Solid {
                kind: p.kind,
                body: Body::Ellipsoid { radii: core * 0.8, parts },
                obstacle: Some(id),
                hp,
                max_hp: hp,
                color: if black { BLACK_ROCK } else { (v % BIG_VARIANTS) / BIG_COPIES },
            },
            Pieces { mask: model.full_mask(), each, per, variant: v, full: model.full_mask() },
        )).id();
        return Some(e);
    }
    Some(match p.kind {
        Kind::Palm if is_maple(p.variant) => {
            let m = &kit.maples[(p.variant - PALM_VARIANTS).min(maple::VARIANTS - 1)];
            let r = (m.r0 + 0.06) * p.scale;
            // Стена ствола только до верхушки: над кроной можно летать.
            let top = p.pos.y + m.height * p.scale + 0.5;
            let id = obstacles.add(Shape::Circle { at: p.pos.xz(), r, below: crate::camp::mine::MINE_TOP, top, stand: false }, p.pos.xz(), r);
            // Больше дерево — больше запас: рубится дольше, а дерево падает с каждого удара.
            let hp = m.hp * p.scale;
            let solid = Solid {
                kind: p.kind,
                body: Body::Trunk { lean: Vec3::ZERO, height: m.height * p.scale, r0: m.r0 * p.scale, r1: m.r1 * p.scale, rings: 0.0 },
                obstacle: Some(id),
                hp,
                max_hp: hp,
                color: MAPLE_COLOR,
            };
            commands
                .spawn((tf, Visibility::default(), solid, idx))
                .with_children(|c| {
                    c.spawn((Mesh3d(m.trunk.clone()), MeshMaterial3d(kit.maple_bark_mat.clone())));
                    c.spawn((Mesh3d(m.leaves.clone()), MeshMaterial3d(kit.trunk_mat.clone())));
                })
                .id()
        }
        Kind::Palm => {
            let (trunk, leaves, lean, height) = &kit.palms[p.variant];
            let r = (models::PALM_R0 + 0.06) * p.scale;
            let top = p.pos.y + *height * p.scale + 0.5;
            let id = obstacles.add(Shape::Circle { at: p.pos.xz(), r, below: crate::camp::mine::MINE_TOP, top, stand: false }, p.pos.xz(), r);
            let solid = Solid {
                kind: p.kind,
                body: Body::Trunk {
                    lean: tf.rotation * *lean * p.scale,
                    height: height * p.scale,
                    r0: models::PALM_R0 * p.scale,
                    r1: models::PALM_R1 * p.scale,
                    rings: models::palm_rings(*height),
                },
                obstacle: Some(id),
                hp: 1.0,
                max_hp: 1.0,
                color: 0,
            };
            commands
                .spawn((tf, Visibility::default(), solid, idx))
                .with_children(|c| {
                    c.spawn((Mesh3d(trunk.clone()), MeshMaterial3d(kit.bark_mat.clone())));
                    c.spawn((Mesh3d(leaves.clone()), MeshMaterial3d(kit.leaf_mat.clone())));
                })
                .id()
        }
        Kind::Bush => {
            let mut bush = commands.spawn((
                idx,
                Mesh3d(kit.bushes[p.variant].clone()),
                MeshMaterial3d(kit.trunk_mat.clone()),
                tf,
                Solid {
                    kind: p.kind,
                    body: Body::Sphere {
                        lift: 0.45 * p.scale,
                        r: 0.95 * p.scale,
                    },
                    obstacle: None,
                    hp: 2.0,
                    max_hp: 2.0,
                    color: 0,
                },
            ));
            // Каждый третий куст — с ягодами (всегда один и тот же в этом мире).
            if (idx.0 ^ idx.0 >> 29).wrapping_mul(2_654_435_761) >> 16 & 0xff < 90 {
                bush.insert(BerryBush).with_child((Mesh3d(kit.berries[p.variant].clone()), MeshMaterial3d(kit.berry_mat.clone()), Transform::default()));
            }
            bush.id()
        }
        // Все камни — глыбы из кусков (выше).
        Kind::Rock => return None,
    })
}

pub(crate) fn spawn_grass(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    chunk: IVec2,
    g: GrassMeshes,
    grass_mat: &Handle<FoliageMaterial>,
) {
    let center = chunk_center(chunk);
    if g.grass.is_empty() {
        return;
    }
    commands.spawn((
        GrassChunk {
            chunk,
            tufts: g.tufts,
        },
        crate::world::ChunkOf(chunk),
        Mesh3d(meshes.add(models::with_final_aabb(g.grass.build_sway(models::grass_sway)))),
        MeshMaterial3d(grass_mat.clone()),
        Transform::from_translation(center),
        VisibilityRange::abrupt(0.0, GRASS_DISTANCE),
        bevy::light::NotShadowCaster,
    ));
}

fn chunk_center(chunk: IVec2) -> Vec3 {
    Vec3::new(
        (chunk.x * CHUNK) as f32 + CHUNK as f32 / 2.0,
        0.0,
        (chunk.y * CHUNK) as f32 + CHUNK as f32 / 2.0,
    )
}

/// Материалы растительности для пересборки травы.
#[derive(Resource)]
pub(crate) struct NatureMats {
    pub(crate) grass: Handle<FoliageMaterial>,
}

/// Меш травы и водорослей одного чанка; `tufts` — сколько в нём пучков.
#[derive(Component)]
pub struct GrassChunk {
    chunk: IVec2,
    tufts: usize,
}

pub(crate) struct GrassMeshes {
    grass: models::Builder,
    tufts: usize,
}

/// Скошенные места: (x, z, радиус) по чанкам.
#[derive(Resource, Default)]
pub(crate) struct GrassCuts(pub(crate) HashMap<IVec2, Vec<Vec3>>);

/// Радиус покоса косой. По нему же узнаётся, что круг сделала коса: только она срезает камыш
/// (по сети идут те же круги, поэтому камыш пропадает у всех).
pub const SCYTHE_CUT: f32 = 1.2;

/// Срезает ли круг покоса камыш в точке `p`.
pub(crate) fn cuts_reed(c: &Vec3, p: Vec2) -> bool {
    (c.z - SCYTHE_CUT).abs() < 1e-3 && p.distance(c.xy()) < c.z
}

/// Скосить траву в круге. За срезанное приходит `Gain` с травой.
#[derive(Message, Clone, Copy)]
pub struct CutGrass {
    pub at: Vec2,
    pub r: f32,
    /// Откуда полетит иконка травы.
    pub from: Vec3,
    /// Лишняя трава от удачи косы.
    pub extra: u32,
}

/// Пересобрать траву в этих чанках без покоса (поставили или сломали блок, загрузили постройки).
#[derive(Message, Clone, Default)]
pub struct RegrowGrass(pub Vec<IVec2>);

/// Блоки над точкой земли: пучок или цветок шириной `r` и высотой `h` торчал бы сквозь них.
/// Раньше смотрели одну точку у корня, и трава лезла через плиты, края блоков и блоки чуть над землёй.
pub(crate) fn built_over(p: Vec3, r: f32, h: f32) -> bool {
    crate::building::grid::overlaps(p + Vec3::new(-r, 0.08, -r), p + Vec3::new(r, h, r))
}

/// Чанк травы, в котором лежит точка мира.
pub fn grass_chunk_of(p: Vec3) -> IVec2 {
    (p.xz() / CHUNK as f32).floor().as_ivec2()
}

/// Сколько пучков морской травы в клетке сетки травы (0, 1 или 2) на глубине `depth` (м воды).
/// Пятна ковра по шуму с песчаными полянами между ними; глубже `seagrass_depth.1` трава редеет
/// и сходит на нет, глубокий песок остаётся открытым.
fn seagrass_tufts(x: f32, z: f32, depth: f32, roll: f32) -> usize {
    let f = crate::underwater::config::cfg();
    let (shallow, deep) = f.seagrass_depth;
    let blend = f.depth_blend.max(0.05);
    let smooth = |a: f32, b: f32, v: f32| {
        let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    // Вход у берега — за `depth_blend`, уход в глубину — шире (пятна редеют постепенно).
    let zone = smooth(shallow, shallow + blend, depth) * (1.0 - smooth(deep, deep + 1.5 + blend * 2.0, depth));
    if zone <= 0.0 {
        return 0;
    }
    // Крупные пятна ковра и мелкая рябь по краю: края не круглые.
    let patch = terrain::fbm(x * 0.055, z * 0.055, 2, 77) + 0.12 * (terrain::fbm(x * 0.4, z * 0.4, 1, 79) - 0.5);
    // Глубже пятна меньше: порог выше.
    let need = 0.5 + 0.2 * (1.0 - zone);
    let cover = smooth(need, need + 0.08, patch) * zone;
    let want = cover * f.seagrass.density.max(0.0);
    want.floor() as usize + usize::from(roll < want.fract())
}

/// Вид пучка морской травы: размеры и цвета корня/кончика (sRGB).
struct SeaTuft {
    width: f32,
    height: f32,
    root: [f32; 3],
    tip: [f32; 3],
}

/// Пучок морской травы на глубине `depth`. У самого берега (`seagrass.shore_blend`) плавно
/// переходит в обычную траву: выше, светлее, цвет травы суши. Кончик всегда под водой.
fn seagrass_look(x: f32, z: f32, depth: f32, rng: &mut models::Rng) -> Option<SeaTuft> {
    let f = crate::underwater::config::cfg();
    let sg = &f.seagrass;
    let (a, b) = sg.shore_blend;
    let sea = ((depth - a) / (b - a).max(0.01)).clamp(0.0, 1.0);
    let sea = sea * sea * (3.0 - 2.0 * sea);
    let land = terrain::grass_color(x.round() as i32, z.round() as i32);
    let mix = |l: [f32; 3], w: [f32; 3]| [l[0] + (w[0] - l[0]) * sea, l[1] + (w[1] - l[1]) * sea, l[2] + (w[2] - l[2]) * sea];
    // Пятнами чуть темнее/светлее: ковёр не однотонный.
    let k = 0.86 + 0.28 * terrain::fbm(x * 0.3, z * 0.3, 1, 78);
    let shade = |c: [f32; 3]| c.map(|v| (v * k).min(1.0));
    let land_h = rng.range(0.33, 0.85);
    let sea_h = rng.range(sg.height.0, sg.height.1);
    let height = (land_h + (sea_h - land_h) * sea).min(depth - 0.06);
    if height < 0.08 {
        return None;
    }
    let width = height * rng.range(0.9, 1.3) + (1.0 - sea) * 0.2;
    Some(SeaTuft { width, height, root: shade(mix([land[0] * 0.8, land[1] * 0.8, land[2] * 0.8], sg.base)), tip: shade(mix(land, sg.tip)) })
}

/// Трава и водоросли чанка. Пучки в скошенных кругах и на выкопанной земле пропускаются,
/// у каждого пучка свои случайные числа: вырез не меняет соседей.
pub(crate) fn grass_chunk(chunk: IVec2, cuts: &[Vec3]) -> GrassMeshes {
    let (cx, cz) = (chunk.x, chunk.y);
    let sea = SEA_LEVEL as f32 + 0.6;
    let center = chunk_center(chunk);
    let mut b = models::Builder::default();
    let mut tufts = 0;
    let test = crate::testworld::active();
    // Есть ли в этом чанке вообще постройки: в диком чанке каждый пучок их не ищет.
    let built = {
        let side = crate::building::grid::CHUNK as f32 * crate::building::grid::CELL;
        let lo = (chunk * CHUNK).as_vec2() - 1.0;
        let hi = lo + CHUNK as f32 + 2.0;
        crate::building::grid::with(|g| {
            !g.all_free().is_empty()
                || g.chunk_keys().iter().any(|k| {
                    let a = k.as_vec3().xz() * side;
                    a.x < hi.x && a.y < hi.y && a.x + side > lo.x && a.y + side > lo.y
                })
        })
        .unwrap_or(false)
    };
    let mut cell = cell_rng(cx, cz, 55);
    // Правки 2026-12-12c: «траву гуще» — шаг сетки пучков 0,5 м (было 0,62, пучков ×1,5).
    let step = 0.5;
    let n = (CHUNK as f32 / step) as i32;
    for gz in 0..n {
        for gx in 0..n {
            let x = (cx * CHUNK) as f32 + (gx as f32 + cell.next()) * step;
            let z = (cz * CHUNK) as f32 + (gz as f32 + cell.next()) * step;
            let roll = cell.next();
            let mut rng = cell_rng(cx * 64 + gx, cz * 64 + gz, 56);
            // Выкопан хоть один из четырёх узлов вокруг — пучок на кромке ямы свисал бы внутрь (правка 2026-12-18).
            let (nx, nz) = (x.round() as i32, z.round() as i32);
            let (fx, fz) = (x.floor() as i32, z.floor() as i32);
            let dug = [(0, 0), (1, 0), (0, 1), (1, 1)].iter().any(|(dx, dz)| terrain::natural_height(fx + dx, fz + dz) - terrain::node_height(fx + dx, fz + dz) > 0.05);
            if test
                || crate::patchworld::bare(x, z)
                || dug
                || crate::farm::tilled(x, z)
                || cuts.iter().any(|c| Vec2::new(x, z).distance(c.xy()) < c.z)
                || crate::camp::layout::no_grass(x, z)
                || crate::structures::sites::no_grass(x, z)
            {
                continue;
            }
            let ground = terrain::ground_at(x, z);
            let y = terrain::surface_y(x, z) - 0.03;
            // Внутри поставленного блока трава не растёт.
            if built && (built_over(Vec3::new(x, y, z), 0.4, 0.75) || crate::building::grid::door_at(Vec3::new(x, y + 0.15, z))) {
                continue;
            }
            // Морская трава (подводный вариант этой же травы): густой ковёр пятнами на мелководье.
            if ground == Ground::Underwater {
                // Низина ниже моря, но без воды (не соединена с морем): сухой песок, ничего не растёт.
                if !crate::water::is_sea(x, z) {
                    continue;
                }
                // Над провалом в подводные туннели и на его кромке не растёт.
                if crate::seacave::near_hole(Vec2::new(x, z), 1.8) {
                    continue;
                }
                let depth = sea - y;
                let n = seagrass_tufts(x, z, depth, roll);
                for k in 0..n {
                    // Второй пучок той же клетки — со сдвигом (гуще травы на суше в `density` раз).
                    let off = if k == 0 { Vec2::ZERO } else { Vec2::new(rng.range(-0.22, 0.22), rng.range(-0.22, 0.22)) };
                    let (sx, sz) = (x + off.x, z + off.y);
                    let sy = if k == 0 { y } else { terrain::surface_y(sx, sz) - 0.03 };
                    if let Some(t) = seagrass_look(sx, sz, sea - sy, &mut rng) {
                        models::sea_tuft(&mut b, Vec3::new(sx, sy, sz) - center, &mut rng, t.width, t.height, t.root, t.tip);
                        tufts += 1;
                    }
                }
                continue;
            }
            // Крутые склоны тоже зелёные (были лысыми); в обновлении шахт здесь будут скальные выступы.
            if ground != Ground::Grass && !(ground == Ground::Cliff && terrain::natural_ground(nx, nz) == Ground::Grass) {
                continue;
            }
            // Густой ковёр, местами реже; к песку трава редеет и у самой кромки почти пропадает.
            let density = terrain::fbm(x * 0.06, z * 0.06, 2, 66);
            let edge = (terrain::above_beach(x, z) / 1.8).clamp(0.0, 1.0);
            let edge = 0.15 + 0.85 * edge * edge * (3.0 - 2.0 * edge);
            if roll > (density * 1.6 + 0.5).min(1.0) * edge {
                continue;
            }
            // В саду Царь-Древа и обычная трава в тон мху.
            let k = crate::structures::king::garden_at(x, z);
            // И реже: иначе не видно грибов и фонариков сада.
            if (roll * 97.0).fract() < 0.88 * k {
                continue;
            }
            let color = if k > 0.0 { terrain::moss_mix(nx, nz, k) } else { terrain::grass_color(nx, nz) };
            // Янтарный Лес: свой вид травы; у края леса виды перемешаны.
            let at = Vec3::new(x, y, z) - center;
            if terrain::amber_weight(x, z) > 0.15 + 0.7 * cell_rng(cx * 64 + gx, cz * 64 + gz, 57).next() {
                models::amber_tuft(&mut b, at, &mut rng, color);
            } else {
                models::grass_tuft(&mut b, at, &mut rng, color);
            }
            tufts += 1;
        }
    }
    GrassMeshes {
        grass: b,
        tufts,
    }
}

/// Покос и копание: пересобрать траву в задетых чанках; за скошенное — трава в инвентарь.
#[allow(clippy::too_many_arguments)]
fn rebuild_grass(
    mut commands: Commands,
    mut cut: MessageReader<CutGrass>,
    mut dug: MessageReader<crate::world::GroundChanged>,
    (mut built, mut regrow_msg): (MessageReader<crate::building::BuildSound>, MessageReader<RegrowGrass>),
    mut cuts: ResMut<GrassCuts>,
    mut gain: MessageWriter<crate::inventory::Gain>,
    mut grass: Query<(Entity, &mut GrassChunk, &Mesh3d)>,
    mats: Res<NatureMats>,
    mut meshes: ResMut<Assets<Mesh>>,
    stream: Res<crate::world::stream::Stream>,
) {
    // Чанк и откуда летит иконка (только для покоса).
    let mut want: Vec<(IVec2, Option<Vec3>)> = Vec::new();
    let mut extra = 0;
    for c in cut.read() {
        extra = extra.max(c.extra);
        let r = Vec2::splat(c.r);
        let a = ((c.at - r) / CHUNK as f32).floor().as_ivec2();
        let b = ((c.at + r) / CHUNK as f32).floor().as_ivec2();
        for y in a.y..=b.y {
            for x in a.x..=b.x {
                let ch = IVec2::new(x, y);
                cuts.0.entry(ch).or_default().push(c.at.extend(c.r));
                want.push((ch, Some(c.from)));
            }
        }
    }
    for b in built.read() {
        // Блок может лежать на границе чанков.
        for d in [Vec3::new(-0.5, 0.0, -0.5), Vec3::new(0.5, 0.0, -0.5), Vec3::new(-0.5, 0.0, 0.5), Vec3::new(0.5, 0.0, 0.5)] {
            want.push((grass_chunk_of(b.at + d), None));
        }
    }
    for r in regrow_msg.read() {
        want.extend(r.0.iter().map(|c| (*c, None)));
    }
    let mut regrow: Vec<IVec2> = Vec::new();
    for d in dug.read() {
        // Выгруженные чанки трава не строит: при подгрузке она построится заново.
        for c in d.0.iter().filter(|c| stream.loaded(**c)) {
            if !regrow.contains(c) {
                regrow.push(*c);
            }
        }
    }
    let mut cut_total = 0;
    let mut from = Vec3::ZERO;
    let mut done: Vec<IVec2> = Vec::new();
    for (ch, src) in want {
        if done.contains(&ch) || regrow.contains(&ch) {
            continue;
        }
        done.push(ch);
        let list = cuts.0.get(&ch).map(Vec::as_slice).unwrap_or(&[]);
        let g = grass_chunk(ch, list);
        for (_, mut gc, mesh) in &mut grass {
            if gc.chunk == ch {
                if gc.tufts > g.tufts
                    && let Some(f) = src
                {
                    cut_total += gc.tufts - g.tufts;
                    from = f;
                }
                gc.tufts = g.tufts;
                if let Some(mut m) = meshes.get_mut(&mesh.0) {
                    *m = models::with_final_aabb(g.grass.build_sway(models::grass_sway));
                }
                break;
            }
        }
    }
    // После копания меняется высота: трава заново.
    for ch in regrow {
        for (e, gc, _) in &grass {
            if gc.chunk == ch {
                commands.entity(e).despawn();
            }
        }
        let list = cuts.0.get(&ch).map(Vec::as_slice).unwrap_or(&[]);
        let g = grass_chunk(ch, list);
        spawn_grass(&mut commands, &mut meshes, ch, g, &mats.grass);
    }
    if cut_total > 0 {
        // Одна трава за три пучка, но хотя бы одна.
        gain.write(crate::inventory::Gain {
            // В Янтарном Лесу трава своя.
            item: if terrain::amber_weight(from.x, from.z) > 0.5 { crate::inventory::Item::AmberGrass } else { crate::inventory::Item::Fiber },
            count: cut_total.div_ceil(3) as u32 + extra,
            at: from,
            wear: 0,
            mods: None,
        });
        // Изредка в траве попадаются корнеплоды и семена для грядок (из водорослей — нет).
        let h = (from.x * 733.0) as i32 as u32 ^ ((from.z * 911.0) as i32 as u32).rotate_left(13) ^ cut_total as u32;
        let roll = h.wrapping_mul(2_654_435_761) >> 24;
        let food = match roll {
            0..=17 => Some(crate::inventory::Item::Carrot),
            18..=35 => Some(crate::inventory::Item::Potato),
            36..=66 => Some(crate::inventory::Item::WheatSeeds),
            67..=86 => Some(crate::inventory::Item::RadishSeeds),
            _ => None,
        };
        if let Some(item) = food.filter(|_| from.y > crate::water::WATER_Y) {
            gain.write(crate::inventory::Gain { item, count: 1 + (h >> 7 & 1), at: from, wear: 0, mods: None });
        }
    }
}

/// Как часто следы в траве уходят в материал, с.
const TRAIL_STEP: f32 = 1.0 / 40.0;

/// Следы игрока в траве и ветер — в материалы растительности.
#[allow(clippy::too_many_arguments)]
fn update_foliage(
    time: Res<Time>,
    wind: Res<Wind>,
    mut trail: ResMut<GrassTrail>,
    handles: Res<FoliageHandles>,
    extra: Res<WindDriven>,
    player: Query<&Transform, With<Player>>,
    mut materials: ResMut<Assets<FoliageMaterial>>,
    mut wait: Local<f32>,
) {
    // Следы меняют материал травы, и Bevy обходит все её чанки: хватает 40 раз в секунду, на глаз то же.
    *wait += time.delta_secs();
    if *wait < TRAIL_STEP {
        return;
    }
    let dt = std::mem::take(&mut *wait);
    for p in &mut trail.points {
        p.1 -= dt / TRAIL_SECS;
    }
    trail.points.retain(|p| p.1 > 0.0);
    let mut current = None;
    if let Ok(tf) = player.single() {
        let at = tf.translation.xz();
        // Новый след, когда игрок отошёл от последнего на полметра и стоит на земле.
        // В шахте под травой следов нет.
        let on_ground = (tf.translation.y - terrain::surface_y(at.x, at.y)).abs() < 0.6;
        if on_ground {
            current = Some(at);
            if trail.points.last().is_none_or(|l| l.0.distance(at) > 0.5) {
                trail.points.push((at, 1.0));
                let extra = trail.points.len().saturating_sub(TRAIL_POINTS - 1);
                trail.points.drain(..extra);
            }
        }
    }

    let mut points = [Vec4::ZERO; TRAIL_POINTS];
    if let Some(at) = current {
        points[0] = Vec4::new(at.x, at.y, 0.9, 1.0);
    }
    for (slot, (at, k)) in points[1..].iter_mut().zip(&trail.points) {
        *slot = Vec4::new(at.x, at.y, 0.8, *k);
    }
    let w = wind.direction.normalize_or(Vec2::X);
    let wind_v = Vec4::new(w.x, w.y, wind.strength, wind.frequency);
    // Материал меняем, только если значения правда другие: изменённый материал заставляет Bevy
    // каждый кадр заново проверять все объекты с ним (тысячи пальм — это был главный тормоз кадра).
    // Следы игрока нужны только траве (у пальм и кустов приминания нет), ветер почти не меняется.
    let plain = handles.0.iter().enumerate().map(|(k, h)| (k == GRASS_HANDLE, h)).chain(extra.0.iter().map(|h| (false, h)));
    for (trail_too, h) in plain.chain(extra.1.iter().map(|h| (true, h))) {
        let same = materials.get(h).is_none_or(|m| {
            m.extension.wind == wind_v && (!trail_too || m.extension.trail.points == points)
        });
        if !same && let Some(mut m) = materials.get_mut(h) {
            m.extension.wind = wind_v;
            if trail_too {
                m.extension.trail.points = points;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_is_stable_and_reasonable() {
        let _g = crate::world::terrain::lock_seed(0);
        let a = plan();
        let b = plan();
        assert_eq!(a.len(), b.len());
        let count = |k: Kind| a.iter().filter(|p| p.kind == k).count();
        for k in [Kind::Palm, Kind::Bush, Kind::Rock] {
            assert!(count(k) > 30, "{k:?}: {}", count(k));
        }
        assert!(a.iter().all(|p| p.pos.xz().length() >= SPAWN_CLEAR));
    }

    /// Планы чанков вместе дают ровно план на весь мир: тот же порядок ключей и те же места.
    #[test]
    fn chunk_plans_match_world_plan() {
        let _g = crate::world::terrain::lock_seed(0);
        let world = plan();
        let mut by_chunk: HashMap<u64, Vec3> = HashMap::new();
        let r = crate::world::terrain::LEGACY_HALF / crate::world::CHUNK;
        for z in -r..r {
            for x in -r..r {
                for p in plan_chunk(IVec2::new(x, z)) {
                    assert!(by_chunk.insert(p.key, p.pos).is_none(), "ключ дважды: {}", p.key);
                }
            }
        }
        assert_eq!(by_chunk.len(), world.len());
        for p in &world {
            assert_eq!(by_chunk.get(&p.key), Some(&p.pos));
        }
    }

        /// Над верхушкой дерева стены нет, но и встать на ствол, как на мебель, нельзя.
    #[test]
    fn trunk_wall_ends_at_the_tree_top() {
        let mut o = Obstacles::default();
        let at = Vec2::new(5.0, 5.0);
        o.add(Shape::Circle { at, r: 0.5, below: f32::MIN, top: 20.0, stand: false }, at, 0.5);
        let p = Vec2::new(5.2, 5.0);
        assert!(o.push_out_at(p, 0.3, 10.0).distance(at) > 0.79);
        assert_eq!(o.push_out_at(p, 0.3, 25.0), p);
        assert!(o.furniture_top(p, 0.3, 20.0).is_none());
    }

    /// Морская трава: у самой кромки и в глубине её нет, на мелководье — ковёр пятнами; кончик под водой.
    #[test]
    fn seagrass_thins_with_depth_and_stays_under_water() {
        let _g = terrain::lock_seed(0);
        let f = crate::underwater::config::cfg();
        let count = |d: f32| (0..600).map(|k| seagrass_tufts(k as f32 * 1.7, k as f32 * 0.9, d, (k as f32 * 0.37).fract())).sum::<usize>();
        assert_eq!(count(f.seagrass_depth.0 - 0.05), 0);
        assert_eq!(count(f.seagrass_depth.1 + 1.6 + f.depth_blend * 2.0), 0);
        let shallow = count(f.seagrass_depth.0 + f.depth_blend + 0.3);
        assert!(shallow > 100 && shallow < 600 * 3, "ковёр с полянами: {shallow}");
        assert!(count(f.seagrass_depth.1 + 1.0) < shallow);
        let mut r = Rng::new(5);
        for d in [0.3, 0.5, 1.0, 3.0] {
            for k in 0..20 {
                if let Some(t) = seagrass_look(k as f32, 2.0, d, &mut r) {
                    assert!(t.height > 0.0 && t.height <= d - 0.05, "{d}: {}", t.height);
                    assert!(t.root.iter().chain(&t.tip).all(|c| c.is_finite()));
                }
            }
        }
    }

    /// Под блоком, который висит чуть над землёй, и вплотную к нему трава не растёт; снесли — вернулась.
    #[test]
    fn no_grass_through_blocks() {
        use crate::building::{blocks::Block, grid, shapes};
        let _g = terrain::lock_seed(0);
        // Луг 4 × 4 м без лагеря и построек, целиком в одном чанке.
        let meadow = |x: f32, z: f32| {
            (0..25).all(|i| {
                let (x, z) = (x - 0.5 + (i % 5) as f32, z - 0.5 + (i / 5) as f32);
                terrain::ground_at(x, z) == Ground::Grass && !crate::camp::layout::no_grass(x, z) && !crate::structures::sites::no_grass(x, z)
            })
        };
        let side = CHUNK as f32;
        let (x, z) = (-40..40)
            .flat_map(|i| (-40..40).map(move |k| (i as f32 * 4.0, k as f32 * 4.0)))
            .find(|(x, z)| x.rem_euclid(side) < side - 5.0 && z.rem_euclid(side) < side - 5.0 && x.rem_euclid(side) > 1.0 && z.rem_euclid(side) > 1.0 && meadow(*x, *z))
            .expect("луг на острове есть");
        let ch = grass_chunk_of(Vec3::new(x, 0.0, z));
        let wild = grass_chunk(ch, &[]).tufts;
        let cell = grid::world_cell(Vec3::new(x, terrain::surface_y(x, z) + 0.5, z));
        let part = grid::Part { block: Block::Stone, mask: shapes::FULL, orient: 0 };
        let all = || (0..9).map(|i| cell + IVec3::new(i % 3, 0, i / 3));
        grid::with_mut(|g| all().for_each(|c| { g.add(c, part); }));
        let under = grass_chunk(ch, &[]).tufts;
        let p = (cell.as_vec3() + Vec3::new(1.5, 0.0, 1.5)) * grid::CELL;
        assert!(built_over(p - Vec3::Y * 0.4, 0.4, 0.75) && !built_over(p + Vec3::X * 5.0, 0.4, 0.75));
        grid::with_mut(|g| g.clear());
        assert!(wild >= under + 5, "пучков {wild} → {under}");
        assert_eq!(grass_chunk(ch, &[]).tufts, wild);
    }

    #[test]
    fn trunks_push_out_and_rocks_have_tops() {
        let mut o = Obstacles::default();
        o.add(
            Shape::Circle {
                at: Vec2::new(10.0, 10.0),
                r: 1.0,
                below: f32::MIN, top: f32::INFINITY, stand: false },
            Vec2::new(10.0, 10.0),
            1.0,
        );
        let p = o.push_out(Vec2::new(10.5, 10.0), 0.3);
        assert!((p - Vec2::new(10.0, 10.0)).length() >= 1.29);

        // Глыба: стена на уровне груди с запасом на тело, с крыши видно верх, в стороне свободно.
        let mut b = Obstacles::default();
        let id = b.add_boulders(&[]);
        add_chunk(&mut b, id, &Transform::from_xyz(5.0, 1.0, 5.0), &(Vec3::ZERO, Vec3::new(1.0, 1.0, 0.5), Quat::from_rotation_y(0.4)));
        let c = Vec2::splat(5.0);
        assert!((b.rock_top(c).unwrap() - (1.0 + CHUNK_FILL)).abs() < 1e-3);
        assert!(b.rock_wall(c, 0.25, 0.0, 0.45) && !b.rock_wall(c, 0.25, 1.9, 0.45), "сверху на ней стоят");
        let out = c + Vec2::from_angle(-0.4) * (CHUNK_FILL + 0.15);
        assert!(b.rock_top(out).is_none() && b.rock_wall(out, 0.25, 0.0, 0.45) && !b.rock_wall(out, 0.1, 0.0, 0.45), "запас на тело");
        let rock = Shape::Ellipsoid {
            center: Vec3::new(0.0, 5.0, 0.0),
            radii: Vec3::new(2.0, 1.0, 1.0),
            yaw: 0.0,
        };
        o.add(rock, Vec2::ZERO, 2.0);
        assert!((o.rock_top(Vec2::ZERO).unwrap() - 6.0).abs() < 1e-4);
        assert!(o.rock_top(Vec2::new(1.5, 0.0)).is_some());
        assert!(o.rock_top(Vec2::new(0.0, 1.5)).is_none());
    }
}

#[cfg(test)]
mod survey {
    use super::*;

    /// Ближайшие к точке появления пальмы и камни (для снимков).
    #[test]
    #[ignore]
    fn print_near_spawn() {
        let mut v: Vec<_> = plan().into_iter().filter(|p| p.kind != Kind::Bush).collect();
        v.sort_by(|a, b| a.pos.xz().length().total_cmp(&b.pos.xz().length()));
        for p in v.iter().filter(|p| p.kind == Kind::Rock).take(6) {
            eprintln!("{:?} {:.1} {:.1} {:.1} s{:.2}", p.kind, p.pos.x, p.pos.y, p.pos.z, p.scale);
        }
    }

    #[test]
    fn furniture_blocks_below_its_top_and_holds_above() {
        let mut o = Obstacles::default();
        o.add_furniture(Vec2::ZERO, 0.6, -1.0, 0.9);
        let p = Vec2::new(0.3, 0.0);
        assert!(o.push_out_at(p, 0.3, 0.0).x > 0.89);
        assert_eq!(o.push_out_at(p, 0.3, 0.9), p);
        assert_eq!(o.furniture_top(p, 0.3, 0.9), Some(0.9));
        assert_eq!(o.furniture_top(p, 0.3, 0.0), None);
        // Поиск места появления мебель обходит всегда; ствол высоты не имеет.
        assert!(o.push_out(p, 0.3).x > 0.89);
        o.add_circle(Vec2::new(5.0, 0.0), 0.5);
        assert_eq!(o.furniture_top(Vec2::new(5.0, 0.0), 0.3, 100.0), None);
    }
}
