//! Улитки (Prerelease Part 3, п. 1.1): ползают по влажным зелёным местам, оставляют едва заметный
//! слизистый след, от удара умирают и роняют панцирь — материал рукоятей и вставок на наковальне
//! (`inventory::mods::Material::SnailShell`, сила между железом и золотом).
//!
//! Устройство:
//! - Появление: раз в `SPAWN_EVERY` с — одна попытка в кольце вокруг игрока (`super::spawn_spot`),
//!   шанс по биому (`biome_weight`: Dream 1, Янтарный лес 0.6, Дюны 0), не больше `MAX_SNAILS` вокруг.
//!   Иногда рядом вторая. Размер — `Size::pick` (маленькая 40 %, средняя 40 %, большая 20 %).
//! - Модель гладкая (`structures::geo::Geo`): тело-нога с поднятой головой и рожками, раковина-спираль
//!   (труба по логарифмической спирали). Тело и раковина — отдельные дети: тело «дышит» и тянется
//!   при ползании, раковина чуть покачивается. Размер — масштаб корня.
//! - Ходьба — `super::walk`: ползёт 5–14 с, потом стоит 2–7 с, поворачивает плавно
//!   (желаемый поворот меняется медленно), упёрлась — отворачивает.
//! - След (`Trail`, правки 2026-12-12): сплошная лента по пути передней точки подошвы — тянется под всей
//!   улиткой от головы до хвоста и дальше назад, повторяет каждый поворот. Точки через `TRAIL_STEP × масштаб` м,
//!   у каждой свой возраст: прозрачность в цвете вершин, за `TRAIL_LIFE` с гаснет, старый конец сходит на нет.
//!   Меш ленты пересобирается при новой точке и раз в `TRAIL_REFRESH` с. Дальше `TRAIL_NEAR` от игрока не тянется.
//!   Улитку убили — лента догорает сама.
//! - Анимация: волна по телу (вытягивается и сжимается) идёт по пройденному пути, скорость в такт волне,
//!   раковина покачивается; наклон по склону сглажен.
//! - Удар (`CritterHit`) — мягкий «плюх», выпадает 1 панцирь (у большой иногда 2: `shells`), а модель
//!   сплющивается (`Squash`, `squash_pose`) и исчезает. Живой она перестаёт быть сразу (`squash`): второй раз
//!   не ударить, по сети не идёт. Чужой удар у гостя — то же, см. `net::sync_critters`.
//! - `/critter snail [n]` — рядом с игроком, размеры вперемешку.
//! - Сеть (`net::sync_critters`): у гостя улитки хоста (`NetCritter`) не думают — `puppet` досчитывает волну
//!   по присланной скорости и тянет свой след. Внешность — `look_pack` (тело, раковина, размер, фаза).

use super::{Critter, CritterHit, CritterSummon, Kind, Look, NetCritter, NetKind, NetSpawn, Shared, Walker};
use crate::inventory::{DropItem, Item, Stack};
use crate::nature::Obstacles;
use crate::nature::models::Rng;
use crate::player::Player;
use crate::structures::geo::{Geo, Rgb, mix, shade};
use crate::world::terrain::{Biome, biome_at};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

/// Сколько улиток вокруг игрока самое большее.
const MAX_SNAILS: usize = 8;
/// Раз во сколько секунд пробуем добавить улитку.
const SPAWN_EVERY: f32 = 2.0;
/// Шанс попытки в обычном биоме (умножается на `biome_weight`).
const SPAWN_CHANCE: f32 = 0.8;
/// Скорость средней улитки, м/с.
const SPEED: f32 = 0.05;
/// След: время жизни, шаг точек (на единицу масштаба), как часто обновлять прозрачность, ближе скольких метров
/// к игроку тянуть, ширина (на единицу масштаба).
const TRAIL_LIFE: f32 = 30.0;
const TRAIL_STEP: f32 = 0.012;
const TRAIL_REFRESH: f32 = 0.5;
const TRAIL_NEAR: f32 = 35.0;
const TRAIL_WIDTH: f32 = 0.05;
/// Прозрачность свежего следа.
const TRAIL_ALPHA: f32 = 0.32;
/// Передняя точка подошвы в осях модели (голова в −Z).
const SOLE_FRONT: Vec3 = Vec3::new(0.0, 0.0, -0.095);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    Small,
    Medium,
    Large,
}

impl Size {
    pub const ALL: [Size; 3] = [Size::Small, Size::Medium, Size::Large];

    /// Размер по случайному числу 0..1: маленькая 40 %, средняя 40 %, большая 20 %.
    pub fn pick(r: f32) -> Size {
        if r < 0.4 {
            Size::Small
        } else if r < 0.8 {
            Size::Medium
        } else {
            Size::Large
        }
    }

    /// Масштаб модели (средняя ≈ 60 см от хвоста до рожек; крупнее по просьбам 2026-12-11 и 2026-12-16).
    pub fn scale(self) -> f32 {
        match self {
            // Ещё крупнее: 2026-12-12 (×1.35), 2026-12-16 (×1.6: «ни разу не встретил»).
            Size::Small => 1.95,
            Size::Medium => 3.45,
            Size::Large => 5.2,
        }
    }

    /// Скорость ползания, м/с: большие чуть быстрее.
    pub fn speed(self) -> f32 {
        SPEED * (0.6 + 0.4 * self.scale() / 3.45)
    }
}

/// Сколько панцирей выпадает: маленькая и средняя — 1, большая — 1 или 2 (`r` — случайное 0..1).
pub fn shells(size: Size, r: f32) -> u32 {
    match size {
        Size::Large if r < 0.5 => 2,
        _ => 1,
    }
}

/// Насколько биом подходит улиткам: влажный зелёный Dream — да, Янтарный лес реже, Дюны — нет.
pub fn biome_weight(b: Biome) -> f32 {
    match b {
        Biome::Dream => 1.0,
        Biome::Amber => 0.6,
        Biome::Dunes => 0.0,
    }
}

#[derive(Component)]
pub struct Snail {
    pub size: Size,
    seed: f32,
    /// Время для анимации.
    t: f32,
    moving: bool,
    /// Сколько ещё ползти или стоять, с.
    left: f32,
    /// Желаемый поворот, рад/с (`Walker::turn` плавно к нему тянется).
    want_turn: f32,
    /// Ход волны по телу (растёт с пройденным путём).
    phase: f32,
    /// Лента следа.
    trail: Entity,
    body: Entity,
    shell: Entity,
}

/// Точка следа: где (в мире), вбок (для ширины), вверх, ширина, возраст.
#[derive(Clone, Copy, Debug)]
pub struct TrailPt {
    pub p: Vec3,
    pub side: Vec3,
    pub up: Vec3,
    pub w: f32,
    pub age: f32,
}

/// Лента слизи одной улитки. Точки от старой к новой.
#[derive(Component)]
struct Trail {
    owner: Entity,
    pts: Vec<TrailPt>,
    mesh: Handle<Mesh>,
    /// Секунды до обновления прозрачности.
    refresh: f32,
}

/// Раздавленная улитка: доигрывает сплющивание и исчезает. Уже не моб.
#[derive(Component)]
pub struct Squash {
    t: f32,
    /// Масштаб живой улитки.
    base: Vec3,
}

/// Ключи сплющивания: (секунда, высота, ширина). Удар вниз, упругий отскок, лепёшка, тает.
const SQUASH_KEYS: [(f32, f32, f32); 6] =
    [(0.0, 1.0, 1.0), (0.07, 0.2, 1.4), (0.16, 0.42, 1.2), (0.26, 0.15, 1.42), (0.4, 0.15, 1.42), (0.56, 0.01, 0.01)];

/// Во сколько раз сжата модель через `t` с после удара: (высота, ширина). `None` — уже исчезла.
fn squash_pose(t: f32) -> Option<(f32, f32)> {
    let i = SQUASH_KEYS.iter().rposition(|k| k.0 <= t).unwrap_or(0);
    let (a, b) = (SQUASH_KEYS[i], *SQUASH_KEYS.get(i + 1)?);
    let k = ((t - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
    let k = k * k * (3.0 - 2.0 * k);
    Some((a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k))
}

/// Раздавить улитку: звук, и из живой она становится `Squash`. След догорит сам.
pub fn squash(e: &mut EntityCommands, tf: &Transform) {
    crate::sound::play_at(crate::sound::SfxId::SnailSquish, tf.translation);
    e.try_remove::<(Critter, Snail, Walker, Look, NetCritter, super::NetAnim)>().try_insert(Squash { t: 0.0, base: tf.scale });
}

fn squashing(mut commands: Commands, time: Res<Time>, mut q: Query<(Entity, &mut Transform, &mut Squash)>) {
    for (e, mut tf, mut s) in &mut q {
        s.t += time.delta_secs().min(0.05);
        match squash_pose(s.t) {
            Some((y, xz)) => tf.scale = s.base * Vec3::new(xz, y, xz),
            None => commands.entity(e).despawn(),
        }
    }
}

#[derive(Resource)]
struct SnailAssets {
    bodies: Vec<Handle<Mesh>>,
    shells: Vec<Handle<Mesh>>,
    mat: Handle<StandardMaterial>,
    trail_mat: Handle<StandardMaterial>,
}

pub struct SnailPlugin;

impl Plugin for SnailPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup).add_systems(
            Update,
            (
                (spawn.run_if(super::simulate), summon, crawl.run_if(crate::sky::ticking).run_if(super::simulate), hits).chain().run_if(crate::menu::playing),
                (age_trails.run_if(crate::sky::ticking), puppet, animate).chain().after(crawl).run_if(crate::menu::playing),
                net_spawn,
                squashing.run_if(crate::sky::ticking),
                leave_world,
            ),
        );
    }
}

// ---------- Модель ----------

/// Палитры раковин: основной, полосы, светлый верх.
pub const SHELL_COLORS: [(Rgb, Rgb, Rgb); 3] = [
    ([0.78, 0.56, 0.32], [0.40, 0.24, 0.13], [0.93, 0.82, 0.62]),
    ([0.66, 0.60, 0.46], [0.32, 0.27, 0.19], [0.88, 0.84, 0.72]),
    ([0.86, 0.66, 0.52], [0.50, 0.29, 0.21], [0.98, 0.90, 0.80]),
];
/// Палитры тела: кожа сверху, подошва.
const BODY_COLORS: [(Rgb, Rgb); 2] = [([0.52, 0.47, 0.40], [0.70, 0.65, 0.56]), ([0.42, 0.41, 0.37], [0.62, 0.60, 0.53])];

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Нужно ли перевернуть сетку `surface`, чтобы нормали смотрели наружу (от `inside`): проверка по одной точке.
fn outward_flip(f: &impl Fn(f32, f32) -> Vec3, inside: impl Fn(f32, f32) -> Vec3) -> bool {
    let (u, v, e) = (0.5, 0.3, 0.01);
    let n = (f(u + e, v) - f(u - e, v)).cross(f(u, v + e) - f(u, v - e));
    n.dot(f(u, v) - inside(u, v)) < 0.0
}

/// Сечение тела по доле длины `t` (0 хвост, 1 голова): z, высота центра, полуширина, полувысота.
fn frame(t: f32) -> (f32, f32, f32, f32) {
    let a = t.powf(1.25);
    let env = (a * (1.0 - a) * 4.0).max(0.0).sqrt();
    let w = 0.042 * env * (0.55 + 0.45 * t);
    let h = 0.036 * env * (0.7 + 0.5 * t);
    let lift = smooth(0.62, 1.0, t) * 0.04;
    (0.125 - 0.235 * t, lift + h * 0.3, w, h)
}

/// Точка тела: `t` вдоль, `v` по кругу сечения. Подошва плоская, голова поднята.
fn body_point(t: f32, v: f32) -> Vec3 {
    let (z, yc, w, h) = frame(t);
    let th = v * TAU;
    let (cx, sy) = (th.cos(), th.sin());
    let x = w * cx * (1.0 + 0.08 * (-sy).max(0.0));
    let y = if sy >= 0.0 { yc + h * sy } else { yc + h * 0.3 * sy };
    Vec3::new(x, y, z)
}

/// Тело-нога вдоль Z: хвост в +Z, голова в −Z, плоская подошва на y = 0; рожки.
pub fn body_geo(skin: Rgb, sole: Rgb) -> Geo {
    let mut g = Geo::default();
    g.kind = Some(0);
    let flip = outward_flip(&body_point, |t, _| {
        let (z, yc, _, _) = frame(t);
        Vec3::new(0.0, yc, z)
    });
    g.surface(30, 14, flip, |t, v| {
        let p = body_point(t, v);
        let th = v * TAU;
        let sy = th.sin();
        let c = if sy < -0.25 {
            sole
        } else {
            // Пятнистая кожа, светлее по хребту и к хвосту.
            let spot = (p.z * 160.0 + th.cos() * 6.0).sin() * (th * 3.0 + p.z * 90.0).sin();
            let k = if spot > 0.55 { 0.8 } else { 1.0 } * (0.9 + 0.12 * sy.max(0.0));
            shade(mix(skin, sole, (1.0 - t) * 0.25), k)
        };
        (p, c)
    });
    // Рожки: верхние с глазками, нижние короткие.
    let stalk = shade(skin, 0.85);
    for s in [-1.0f32, 1.0] {
        let (a, b) = (Vec3::new(0.008 * s, 0.056, -0.092), Vec3::new(0.022 * s, 0.1, -0.12));
        g.tube(a, b, 0.0045, 0.003, 6, stalk, Some(stalk));
        g.blob(b, Vec3::splat(0.0058), [0.12, 0.10, 0.10], 0.0, 0);
        let (a, b) = (Vec3::new(0.009 * s, 0.042, -0.106), Vec3::new(0.014 * s, 0.03, -0.13));
        g.tube(a, b, 0.0035, 0.0025, 6, stalk, Some(stalk));
    }
    g
}

/// Витков у раковины, рост радиуса спирали на радиан, радиус спирали у устья, толщина трубы к радиусу.
const TURNS: f32 = 2.6;
const GROW: f32 = 0.135;
const R_END: f32 = 0.05;
const TUBE: f32 = 0.55;
/// Центр спирали (раковина на спине, ось — вбок по X). Ниже прежних 0,1025: спереди и сзади
/// между раковиной и спиной был просвет (правки 2026-12-12c: «панцирь над улиткой летает»).
const SHELL_C: Vec3 = Vec3::new(0.0, 0.085, 0.0);

/// Ось трубы раковины в доле пути `s` (0 вершина, 1 устье): центр, радиальное направление, радиус трубы.
fn whorl(s: f32) -> (Vec3, Vec3, f32) {
    let end = TURNS * TAU;
    let phi = s * end;
    let r = R_END * (GROW * (phi - end)).exp();
    let alpha = phi - end - PI / 2.0;
    // Устье внизу (α = −π/2), большой виток уходит назад, над хвостом; вершина чуть вбок.
    let er = Vec3::new(0.0, alpha.sin(), -alpha.cos());
    let centre = SHELL_C + er * r + Vec3::X * 0.25 * (R_END - r);
    (centre, er, (TUBE * r).max(0.002))
}

/// Точка поверхности раковины: `s` вдоль трубы, `b` по кругу сечения.
fn shell_point(s: f32, b: f32) -> Vec3 {
    let (c, er, r) = whorl(s);
    let beta = b * TAU;
    c + (er * beta.cos() + Vec3::X * beta.sin()) * r
}

/// Раковина-спираль: труба по логарифмической спирали, полоса вдоль витка и линии роста.
pub fn shell_geo(base: Rgb, band: Rgb, light: Rgb) -> Geo {
    let mut g = Geo::default();
    g.kind = Some(0);
    let flip = outward_flip(&shell_point, |s, _| whorl(s).0);
    g.surface(90, 12, flip, |s, b| {
        let p = shell_point(s, b);
        let beta = b * TAU;
        let phi = s * TURNS * TAU;
        let c = if (beta - 0.7).cos() > 0.82 {
            band
        } else if beta.cos() > 0.3 && p.y > SHELL_C.y {
            mix(base, light, 0.6)
        } else {
            base
        };
        // Линии роста поперёк витка.
        let k = if (phi * 9.0).sin() > 0.86 { 0.86 } else { 1.0 };
        (p, shade(c, k))
    });
    // Середина завитка: первый виток — колечко, и сквозь него было видно насквозь.
    g.blob(SHELL_C + Vec3::X * 0.0095, Vec3::new(0.0085, 0.0085, 0.0085), shade(base, 0.85), 0.0, 0);
    // Устье: светлый валик по краю и перламутровая воронка внутрь. Раньше там был плоский почти чёрный
    // круг, и панцирь смотрелся дырявым (правка 2026-12-16).
    let lip = mix(light, [1.0, 0.97, 0.90], 0.5);
    let ring = |s: f32, k: f32, b: f32| {
        let (c, er, r) = whorl(s);
        let beta = b * TAU;
        c + (er * beta.cos() + Vec3::X * beta.sin()) * r * k
    };
    let axis = (whorl(1.0).0 - whorl(0.99).0).normalize_or(Vec3::Y);
    let edge = |u: f32, b: f32| {
        // Валик: полкруга от наружной стенки через край внутрь.
        let a = u * PI;
        let p = ring(1.0, 0.97 + 0.13 * a.cos(), b) + axis * (a.sin() * 0.006);
        (p, lip)
    };
    let out = |u: f32, b: f32| edge(u, b).0;
    let flip = outward_flip(&out, |_, b| ring(1.0, 0.97, b) - axis * 0.004);
    g.surface(6, 16, flip, edge);
    let funnel = |u: f32, b: f32| ring(1.0 - 0.07 * u, 0.86 * (1.0 - 0.35 * u * u), b);
    // Наружу здесь — к оси воронки.
    let flip = !outward_flip(&funnel, |u, _| whorl(1.0 - 0.07 * u).0);
    g.surface(6, 16, flip, |u, b| (funnel(u, b), mix(lip, shade(base, 0.6), u)));
    let end: Vec<Vec3> = (0..12).map(|k| funnel(1.0, k as f32 / 12.0)).collect();
    let deep = (whorl(0.93).0 - whorl(0.92).0).normalize_or(Vec3::Y);
    g.fan(&end, deep, shade(base, 0.55));
    g
}

/// Полоска следа: вдоль Z от −0.5 до 0.5, ширина 1, концы сужены, лицом вверх.
/// Прозрачность точки следа по возрасту: свежая `TRAIL_ALPHA`, к концу жизни плавно в ноль.
pub fn trail_alpha(age: f32) -> f32 {
    TRAIL_ALPHA * (1.0 - age / TRAIL_LIFE).clamp(0.0, 1.0).powf(0.7)
}

/// Лента по точкам: по две вершины на точку (края по `side`), прозрачность в цвете вершин.
/// Самый старый конец и самая свежая точка сходят на нет, чтобы у ленты не было резких торцов.
pub fn trail_mesh(pts: &[TrailPt]) -> Mesh {
    let n = pts.len();
    let mut pos = Vec::with_capacity(n * 2);
    let mut nrm = Vec::with_capacity(n * 2);
    let mut col = Vec::with_capacity(n * 2);
    for (i, t) in pts.iter().enumerate() {
        let end = if i == 0 || i + 1 == n { 0.0 } else { 1.0 };
        // Края ленты чуть уже у самого старого конца.
        let half = t.w * 0.5;
        let lift = t.up * 0.005;
        for s in [-1.0f32, 1.0] {
            pos.push((t.p + lift + t.side * half * s).to_array());
            nrm.push(t.up.to_array());
            col.push([1.0, 1.0, 1.0, trail_alpha(t.age) * end]);
        }
    }
    let mut idx = Vec::with_capacity(n.saturating_sub(1) * 6);
    for i in 0..n.saturating_sub(1) as u32 {
        let k = i * 2;
        idx.extend_from_slice(&[k, k + 2, k + 3, k, k + 3, k + 1]);
    }
    Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nrm)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(bevy::mesh::Indices::U32(idx))
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let trail_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.82, 0.88, 0.86),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 0.08,
        reflectance: 0.9,
        cull_mode: None,
        ..default()
    });
    commands.insert_resource(SnailAssets {
        bodies: BODY_COLORS.iter().map(|&(s, o)| meshes.add(body_geo(s, o).build())).collect(),
        shells: SHELL_COLORS.iter().map(|&(a, b, c)| meshes.add(shell_geo(a, b, c).build())).collect(),
        // Влажное тело и гладкая раковина: блестят.
        mat: mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.32, reflectance: 0.55, ..default() }),
        trail_mat,
    });
}

// ---------- Появление ----------

/// Внешность в одно число (`Look`): тело, раковина, размер, фаза (10 бит).
pub fn look_pack(body: usize, shell: usize, size: Size, seed: f32) -> u32 {
    let size = Size::ALL.iter().position(|s| *s == size).unwrap_or(1) as u32;
    let seed = ((seed.rem_euclid(TAU) / TAU) * 1023.0).round() as u32 & 1023;
    (body as u32 & 15) | (shell as u32 & 15) << 4 | size << 8 | seed << 12
}

/// Обратно из `look_pack` (номера не больше `bodies`/`shells` − 1).
pub fn look_unpack(look: u32, bodies: usize, shells: usize) -> (usize, usize, Size, f32) {
    let body = ((look & 15) as usize).min(bodies.saturating_sub(1));
    let shell = ((look >> 4 & 15) as usize).min(shells.saturating_sub(1));
    let size = Size::ALL[((look >> 8 & 3) as usize).min(2)];
    let seed = (look >> 12 & 1023) as f32 / 1023.0 * TAU;
    (body, shell, size, seed)
}

fn spawn_snail(commands: &mut Commands, meshes: &mut Assets<Mesh>, assets: &SnailAssets, rng: &mut Rng, at: Vec3, size: Size) {
    let pick = |rng: &mut Rng, n: usize| ((rng.next() * n as f32) as usize).min(n - 1);
    let (bi, si) = (pick(rng, assets.bodies.len()), pick(rng, assets.shells.len()));
    let heading = rng.range(0.0, TAU);
    let moving = rng.next() < 0.6;
    let left = rng.range(1.0, 6.0);
    let seed = rng.range(0.0, TAU);
    build_snail(commands, meshes, assets, look_pack(bi, si, size, seed), at, heading, (moving, left));
}

/// Собрать улитку по внешности; `(moving, left)` — с чего начнёт (ползёт ли и сколько).
fn build_snail(commands: &mut Commands, meshes: &mut Assets<Mesh>, assets: &SnailAssets, look: u32, at: Vec3, heading: f32, (moving, left): (bool, f32)) -> Entity {
    let (bi, si, size, seed) = look_unpack(look, assets.bodies.len(), assets.shells.len());
    let k = size.scale();
    let body = commands.spawn((Mesh3d(assets.bodies[bi].clone()), MeshMaterial3d(assets.mat.clone()), Transform::IDENTITY)).id();
    let shell = commands.spawn((Mesh3d(assets.shells[si].clone()), MeshMaterial3d(assets.mat.clone()), Transform::IDENTITY)).id();
    let tf = Transform::from_translation(at).with_rotation(super::ground_rotation(at.xz(), heading)).with_scale(Vec3::splat(k));
    let mesh = meshes.add(trail_mesh(&[]));
    let trail = commands
        .spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(assets.trail_mat.clone()),
            Transform::IDENTITY,
            Visibility::default(),
            NotShadowCaster,
            bevy::camera::visibility::NoFrustumCulling,
        ))
        .id();
    let root = commands
        .spawn((
            Critter { kind: Kind::Snail, radius: 0.09 * k },
            Look(look),
            Walker::new(heading),
            Snail { size, seed, t: 0.0, moving, left, want_turn: 0.0, phase: 0.0, trail, body, shell },
            tf,
            Visibility::default(),
        ))
        .add_children(&[body, shell])
        .id();
    commands.entity(trail).insert(Trail { owner: root, pts: Vec::new(), mesh, refresh: 0.0 });
    root
}

/// Гость: улитка хоста.
fn net_spawn(mut commands: Commands, mut msgs: MessageReader<NetSpawn>, assets: Res<SnailAssets>, mut meshes: ResMut<Assets<Mesh>>) {
    for m in msgs.read().filter(|m| m.kind == NetKind::Snail) {
        let heading = m.rot.to_euler(EulerRot::YXZ).0;
        let e = build_snail(&mut commands, &mut meshes, &assets, m.look, m.at, heading, (false, 1.0));
        commands.entity(e).insert((NetCritter(m.id), super::NetAnim::default(), Transform::from_translation(m.at).with_rotation(m.rot).with_scale(Vec3::splat(m.scale))));
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<SnailAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
    obstacles: Res<Obstacles>,
    shared: Res<Shared>,
    player: Query<&Transform, With<Player>>,
    critters: Query<(&Critter, &Transform)>,
    mut rng: Local<Option<Rng>>,
    mut cooldown: Local<f32>,
) {
    let Ok(p) = player.single() else { return };
    *cooldown -= time.delta_secs();
    if *cooldown > 0.0 {
        return;
    }
    *cooldown = SPAWN_EVERY;
    let rng = rng.get_or_insert_with(|| Rng::new(0x5A_11 ^ crate::world::terrain::world_seed() as u64));
    // В сети — вокруг случайного игрока (хост ведёт животных и у гостей).
    let Some(centre) = super::spawn_center(rng, &shared.players(Some(p.translation))) else { return };
    if super::count_near(&critters, Kind::Snail, centre) >= MAX_SNAILS {
        return;
    }
    let r = 0.09 * Size::Large.scale();
    let Some(at) = super::spawn_spot(rng, centre, r, &obstacles, 4) else { return };
    if rng.next() >= SPAWN_CHANCE * biome_weight(biome_at(at.x, at.z)) {
        return;
    }
    let size = Size::pick(rng.next());
    spawn_snail(&mut commands, &mut meshes, &assets, rng, at, size);
    // Иногда рядом вторая.
    if rng.next() < 0.25
        && let Some(near) = super::near_spot(rng, at.xz(), 1.2, r, &obstacles)
    {
        let size = Size::pick(rng.next());
        spawn_snail(&mut commands, &mut meshes, &assets, rng, near, size);
    }
}

#[allow(clippy::too_many_arguments)]
fn summon(
    mut commands: Commands,
    mut msgs: MessageReader<CritterSummon>,
    assets: Res<SnailAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
    obstacles: Res<Obstacles>,
    mut chat: ResMut<crate::chat::ChatState>,
    time: Res<Time>,
    mut rng: Local<Option<Rng>>,
) {
    let rng = rng.get_or_insert_with(|| Rng::new(0xC0_11 ^ crate::world::terrain::world_seed() as u64));
    for m in msgs.read().filter(|m| m.kind == Kind::Snail) {
        let mut made = 0;
        // Размеры вперемешку: по кругу с случайного, одна — случайного размера.
        let first = (rng.next() * 3.0) as usize;
        for i in 0..m.count {
            let size = if m.count > 1 { Size::ALL[(first + i) % 3] } else { Size::pick(rng.next()) };
            if let Some(at) = super::near_spot(rng, m.at.xz(), 1.5, 0.09 * size.scale(), &obstacles) {
                spawn_snail(&mut commands, &mut meshes, &assets, rng, at, size);
                made += 1;
            }
        }
        let text = if made == 0 { "Здесь улитке негде ползать".to_string() } else { format!("Улиток: {made}") };
        chat.reply(text, time.elapsed_secs());
    }
}

// ---------- Ползание и след ----------

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn crawl(
    time: Res<Time>,
    obstacles: Res<Obstacles>,
    player: Query<&Transform, (With<Player>, Without<Snail>)>,
    mut q: Query<(&mut Transform, &mut Walker, &mut Snail, &Critter), Without<NetCritter>>,
    mut trails: Query<&mut Trail>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut rng: Local<Option<Rng>>,
) {
    let dt = time.delta_secs().min(0.1);
    let rng = rng.get_or_insert_with(|| Rng::new(0xC4_A7));
    let me = player.single().map(|p| p.translation).ok();
    for (mut tf, mut w, mut s, c) in &mut q {
        s.left -= dt;
        if s.left <= 0.0 {
            s.moving = !s.moving;
            s.left = if s.moving { rng.range(5.0, 14.0) } else { rng.range(2.0, 7.0) };
            s.want_turn = if s.moving { rng.range(-0.35, 0.35) } else { 0.0 };
        } else if s.moving && rng.next() < dt * 0.25 {
            // Медленно меняет, куда заворачивает.
            s.want_turn = rng.range(-0.35, 0.35);
        }
        if w.blocked {
            // Упёрлась: отворачивает в ту сторону, куда уже клонило.
            s.want_turn = 0.6 * if s.want_turn < 0.0 { -1.0 } else { 1.0 };
        }
        let k = s.size.scale();
        // Скорость в такт волне по телу: вытянулась — проползла чуть больше.
        let surge = 1.0 + 0.35 * (s.phase * TAU).sin();
        let target = if s.moving { s.size.speed() * surge } else { 0.0 };
        let ease = 1.0 - (-1.5 * dt).exp();
        w.speed += (target - w.speed) * ease;
        // Чуть виляет головой на ходу.
        let go = (w.speed / s.size.speed()).clamp(0.0, 1.5);
        let wiggle = 0.08 * (s.t * 0.7 + s.seed).sin() * go;
        let ease_turn = 1.0 - (-0.8 * dt).exp();
        w.turn += (s.want_turn * go.min(1.0) + wiggle - w.turn) * ease_turn;
        let before = tf.rotation;
        super::walk(&mut tf, &mut w, c.radius, dt, &obstacles);
        // Наклон по склону догоняет плавно, без рывков на кочках.
        tf.rotation = before.slerp(tf.rotation, 1.0 - (-5.0 * dt).exp());
        // Волна бежит по пройденному пути: ~3 волны на длину тела; стоя — медленно «дышит».
        s.phase += dt * (w.speed / (0.08 * k) + 0.05);
        if let Ok(mut trail) = trails.get_mut(s.trail) {
            lay_trail(&mut trail, &tf, k, me, &mut meshes);
        }
    }
}

/// След: новая точка у передней части подошвы, когда отползла на шаг (только рядом с игроком `me`).
fn lay_trail(trail: &mut Trail, tf: &Transform, k: f32, me: Option<Vec3>, meshes: &mut Assets<Mesh>) {
    let front = tf.transform_point(SOLE_FRONT);
    if !me.is_some_and(|m| m.distance(front) < TRAIL_NEAR) {
        return;
    }
    let step = TRAIL_STEP * k;
    let last = trail.pts.last().map(|t| t.p);
    match last {
        Some(l) if l.distance(front) < step => return,
        // Сорвалась далеко (вызвали командой, телепорт): новая лента.
        Some(l) if l.distance(front) > step * 20.0 => trail.pts.clear(),
        _ => {}
    }
    let up = (tf.rotation * Vec3::Y).normalize_or(Vec3::Y);
    let side = (tf.rotation * Vec3::X).normalize_or(Vec3::X);
    trail.pts.push(TrailPt { p: front, side, up, w: TRAIL_WIDTH * k, age: 0.0 });
    let m = trail.mesh.clone();
    if let Some(mut mesh) = meshes.get_mut(&m) {
        *mesh = trail_mesh(&trail.pts);
    }
}

/// Гость: улитка хоста движется по сети; здесь только волна по телу и свой след.
#[allow(clippy::type_complexity)]
fn puppet(
    time: Res<Time>,
    player: Query<&Transform, (With<Player>, Without<Snail>)>,
    mut q: Query<(&Transform, &Walker, &mut Snail), With<NetCritter>>,
    mut trails: Query<&mut Trail>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let dt = time.delta_secs().min(0.1);
    let me = player.single().map(|p| p.translation).ok();
    for (tf, w, mut s) in &mut q {
        let k = s.size.scale();
        s.phase += dt * (w.speed / (0.08 * k) + 0.05);
        if let Ok(mut trail) = trails.get_mut(s.trail) {
            lay_trail(&mut trail, tf, k, me, &mut meshes);
        }
    }
}

/// Следы стареют: старые точки отпадают, прозрачность обновляется раз в `TRAIL_REFRESH` с.
/// Лента без улитки и без точек исчезает.
fn age_trails(
    mut commands: Commands,
    time: Res<Time>,
    mut meshes: ResMut<Assets<Mesh>>,
    snails: Query<(), With<Snail>>,
    mut q: Query<(Entity, &mut Trail)>,
) {
    let dt = time.delta_secs().min(0.1);
    for (e, mut t) in &mut q {
        for p in &mut t.pts {
            p.age += dt;
        }
        let before = t.pts.len();
        t.pts.retain(|p| p.age < TRAIL_LIFE);
        if t.pts.is_empty() && snails.get(t.owner).is_err() {
            commands.entity(e).despawn();
            continue;
        }
        t.refresh -= dt;
        // Опору под следом убрали (сломали блок, выкопали): полоса сходит на нет в этом месте.
        if t.refresh <= 0.0 {
            for p in t.pts.iter_mut().filter(|p| p.w > 0.0) {
                if crate::camp::mine::ground(p.p + Vec3::Y * 0.12) < p.p.y - 0.12 {
                    p.w = 0.0;
                }
            }
        }
        // Пустую ленту пересобирать незачем: меш уже пуст, Bevy писал бы об этом каждую секунду.
        if t.pts.len() != before || (t.refresh <= 0.0 && !t.pts.is_empty()) {
            t.refresh = TRAIL_REFRESH;
            let m = t.mesh.clone();
            if let Some(mut mesh) = meshes.get_mut(&m) {
                *mesh = trail_mesh(&t.pts);
            }
        }
    }
}

/// Волна по телу (вытягивается и сжимается в такт ходу), дыхание, раковина покачивается и чуть отстаёт.
fn animate(time: Res<Time>, mut snails: Query<(&mut Snail, &Walker)>, mut parts: Query<&mut Transform, Without<Snail>>) {
    let dt = time.delta_secs().min(0.1);
    for (mut s, w) in &mut snails {
        s.t += dt;
        let go = (w.speed / s.size.speed()).clamp(0.0, 1.0);
        let breathe = (s.t * 1.6 + s.seed).sin() * 0.03;
        let wave = (s.phase * TAU).sin();
        let stretch = wave * 0.09 * go;
        let turn = w.turn.clamp(-0.6, 0.6);
        if let Ok(mut b) = parts.get_mut(s.body) {
            // Вытянулась — стала ниже и уже; голова кивает в такт.
            b.scale = Vec3::new(1.0 + breathe - stretch * 0.4, 1.0 + breathe * 1.3 - stretch * 0.6, 1.0 + stretch);
            b.rotation = Quat::from_rotation_y(turn * 0.25) * Quat::from_rotation_x(0.025 * (s.phase * TAU + 1.2).sin() * go);
        }
        if let Ok(mut sh) = parts.get_mut(s.shell) {
            let sway = (s.phase * TAU * 0.5 + s.seed).sin();
            sh.translation = Vec3::new(0.004 * sway * go, 0.004 * (s.t * 1.6 + s.seed + 0.6).sin() + 0.003 * wave.max(0.0) * go, 0.012 * stretch);
            sh.rotation = Quat::from_rotation_x(0.03 * (s.t * 1.6 + s.seed).sin() - 0.05 * stretch) * Quat::from_rotation_z(0.06 * sway * go - turn * 0.12);
        }
    }
}

// ---------- Удар ----------

fn hits(
    mut commands: Commands,
    mut msgs: MessageReader<CritterHit>,
    q: Query<(&Transform, &Snail, Has<NetCritter>)>,
    mut drops: MessageWriter<DropItem>,
    mut rng: Local<Option<Rng>>,
    mut done: Local<Vec<Entity>>,
) {
    let rng = rng.get_or_insert_with(|| Rng::new(0x5E_11));
    done.clear();
    for h in msgs.read().filter(|h| h.kind == Kind::Snail) {
        if done.contains(&h.entity) {
            continue;
        }
        let Ok((tf, s, net)) = q.get(h.entity) else { continue };
        done.push(h.entity);
        squash(&mut commands.entity(h.entity), tf);
        // Улитка хоста у гостя: панцирь роняет хост (один, даже если били двое).
        if net {
            continue;
        }
        let n = shells(s.size, rng.next());
        let at = tf.translation + Vec3::Y * (0.08 * s.size.scale() + 0.1);
        drops.write(DropItem { stack: Stack::new(Item::SnailShell, n), at: Some((at, Vec3::Y * 1.6)), calm: false });
    }
}

/// Вышли в меню — след и раздавленные пропадают вместе с улитками.
fn leave_world(mut commands: Commands, screen: Res<crate::menu::Screen>, q: Query<Entity, Or<(With<Trail>, With<Squash>)>>) {
    if matches!(*screen, crate::menu::Screen::Main | crate::menu::Screen::Worlds | crate::menu::Screen::Create) {
        for e in &q {
            commands.entity(e).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    #[test]
    fn sizes_are_mixed_and_clearly_different() {
        let picks: Vec<Size> = (0..100).map(|i| Size::pick(i as f32 / 100.0)).collect();
        for s in Size::ALL {
            assert!(picks.contains(&s));
        }
        let n = |s: Size| picks.iter().filter(|p| **p == s).count();
        assert!(n(Size::Large) < n(Size::Small) && n(Size::Large) < n(Size::Medium), "большие реже");
        assert!(Size::Medium.scale() / Size::Small.scale() > 1.5 && Size::Large.scale() / Size::Medium.scale() > 1.4);
        assert!(Size::Small.speed() < Size::Large.speed() && Size::Large.speed() < 0.1, "улитки медленные");
    }

    #[test]
    fn shells_drop_one_large_up_to_two() {
        for r in [0.0, 0.3, 0.6, 0.99] {
            assert_eq!(shells(Size::Small, r), 1);
            assert_eq!(shells(Size::Medium, r), 1);
            assert!((1..=2).contains(&shells(Size::Large, r)));
        }
        assert_eq!(shells(Size::Large, 0.1), 2);
    }

    #[test]
    fn squash_flattens_then_ends_without_jumps() {
        assert_eq!(squash_pose(0.0), Some((1.0, 1.0)));
        let (y, xz) = squash_pose(0.07).unwrap();
        assert!(y < 0.3 && xz > 1.2, "сплющилась сразу: {y} {xz}");
        assert!(squash_pose(0.56).is_none() && squash_pose(9.0).is_none(), "не повторяется");
        for k in 0..560 {
            if let (Some(a), Some(b)) = (squash_pose(k as f32 * 0.001), squash_pose((k + 1) as f32 * 0.001)) {
                assert!((a.0 - b.0).abs() < 0.03 && (a.1 - b.1).abs() < 0.03 && b.0 > 0.0);
            }
        }
    }

    #[test]
    fn no_snails_in_dunes() {
        assert_eq!(biome_weight(Biome::Dunes), 0.0);
        assert!(biome_weight(Biome::Amber) > 0.0 && biome_weight(Biome::Amber) < biome_weight(Biome::Dream));
    }

    #[test]
    fn trail_fades_smoothly_and_ribbon_is_finite() {
        assert!((trail_alpha(0.0) - TRAIL_ALPHA).abs() < 1e-6);
        assert_eq!(trail_alpha(TRAIL_LIFE), 0.0);
        for k in 1..100 {
            let t = TRAIL_LIFE * k as f32 / 100.0;
            assert!(trail_alpha(t) <= trail_alpha(t - TRAIL_LIFE / 100.0));
        }
        // Лента по дуге: по две вершины на точку, без NaN, концы прозрачные.
        let pts: Vec<TrailPt> = (0..20)
            .map(|i| {
                let a = i as f32 * 0.1;
                TrailPt { p: Vec3::new(a.sin(), 0.0, a.cos()), side: Vec3::new(a.cos(), 0.0, -a.sin()), up: Vec3::Y, w: 0.1, age: i as f32 }
            })
            .collect();
        let m = trail_mesh(&pts);
        assert_eq!(positions(&m).len(), 40);
        let Some(bevy::mesh::VertexAttributeValues::Float32x4(c)) = m.attribute(Mesh::ATTRIBUTE_COLOR) else { panic!("нет цвета") };
        assert_eq!(c[0][3], 0.0);
        assert_eq!(c[39][3], 0.0);
        assert!(c[20][3] > 0.0);
        let _ = trail_mesh(&[]);
    }

    fn positions(m: &Mesh) -> Vec<[f32; 3]> {
        let Some(VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!("нет вершин") };
        let Some(VertexAttributeValues::Float32x3(n)) = m.attribute(Mesh::ATTRIBUTE_NORMAL) else { panic!("нет нормалей") };
        assert!(p.iter().chain(n.iter()).flatten().all(|v| v.is_finite()), "NaN в вершинах");
        p.clone()
    }

    #[test]
    fn models_have_no_nan_and_sit_on_ground() {
        for &(s, o) in &BODY_COLORS {
            let p = positions(&body_geo(s, o).build());
            assert!(p.len() > 100);
            let low = p.iter().map(|v| v[1]).fold(f32::MAX, f32::min);
            assert!(low.abs() < 0.005, "подошва на земле: {low}");
            // Голова (рожки) впереди, в −Z.
            let front = p.iter().map(|v| v[2]).fold(f32::MAX, f32::min);
            assert!(front < -0.11);
        }
        for &(a, b, c) in &SHELL_COLORS {
            let p = positions(&shell_geo(a, b, c).build());
            assert!(p.len() > 100);
            // Раковина над телом и не выше ~15 см у средней.
            let (low, high) = p.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v[1]), h.max(v[1])));
            assert!(low > 0.0 && high < 0.16, "раковина {low}..{high}");
        }
        let _ = trail_mesh(&[]);
    }

    #[test]
    fn normals_face_outward() {
        // Сетка тела и раковины: нормаль `surface` (по соседям) смотрит от оси.
        let flip_body = outward_flip(&body_point, |t, _| {
            let (z, yc, _, _) = frame(t);
            Vec3::new(0.0, yc, z)
        });
        let flip_shell = outward_flip(&shell_point, |s, _| whorl(s).0);
        for (u, v) in [(0.3, 0.1), (0.6, 0.6), (0.8, 0.9)] {
            let e = 0.01;
            let nb = (body_point(u + e, v) - body_point(u - e, v)).cross(body_point(u, v + e) - body_point(u, v - e));
            let (z, yc, _, _) = frame(u);
            assert_eq!(nb.dot(body_point(u, v) - Vec3::new(0.0, yc, z)) < 0.0, flip_body);
            let ns = (shell_point(u + e, v) - shell_point(u - e, v)).cross(shell_point(u, v + e) - shell_point(u, v - e));
            assert_eq!(ns.dot(shell_point(u, v) - whorl(u).0) < 0.0, flip_shell);
        }
    }

    /// Треугольники модели в `target/snail_tris.txt` (x y z ×3, r g b) — посмотреть без игры.
    #[test]
    #[ignore]
    fn dump_snail_model() {
        let mut out = String::new();
        for g in [body_geo(BODY_COLORS[0].0, BODY_COLORS[0].1), shell_geo(SHELL_COLORS[0].0, SHELL_COLORS[0].1, SHELL_COLORS[0].2)] {
            for (t, c) in g.triangles() {
                for p in t {
                    out += &format!("{} {} {} ", p.x, p.y, p.z);
                }
                out += &format!("{} {} {}\n", c[0], c[1], c[2]);
            }
        }
        std::fs::write(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/snail_tris.txt"), out).expect("запись");
    }

    #[test]
    fn shell_spiral_grows_to_the_mouth() {
        let r = |s: f32| whorl(s).2;
        assert!(r(1.0) > r(0.5) * 2.0 && r(0.5) > r(0.0));
        // Устье внизу посередине раковины.
        let (c, _, _) = whorl(1.0);
        assert!(c.y < SHELL_C.y - R_END * 0.9);
    }
}
