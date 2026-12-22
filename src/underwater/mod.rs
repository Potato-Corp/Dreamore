//! UnderwaterContentPlugin: декор дна, ламинария, кораллы, источники, устрицы, обломки ORION-9, рыбы.
//!
//! ДАННЫЕ. Мир: сетка высот `terrain`, вода — плоскость `WATER_Y` в клетках `water::is_sea`, чанк 32 м,
//! карта конечная и рельеф всегда загружен. Декор — чистая функция (зерно, чанк, природный рельеф):
//! `placement::chunk_instances` даёт список `Inst` с постоянными номерами. `stream` держит чанки рядом
//! с камерой (до `lod.kelp_dist` в underwater_flora.ron): при переходе камеры в другой чанк строит очередь и разбирает её
//! с бюджетом мс на кадр; стоит камера — не делает ничего.
//!
//! МЕШИ. Меш рельефа общий с копанием и с другим материалом, поэтому декор отдельно: на чанк два меша
//! (декор с кораллами и трещинами; ламинария) с цветами в вершинах и одним материалом `UwMaterial`
//! (underwater.wesl: полосы света, дизеринг, снап текселей — как pixel_surface; свечение — как glow
//! кристаллов). PixelMat/CrystalMat напрямую не подошли: у них цвет из uniform (был бы меш на каждый
//! цвет) и свой туман, не знающий о подводном.
//!
//! БЮДЖЕТ. На чанк 0–2 сущности + место обломков (1 меш). Настоящие сущности только рядом: устрицы
//! (≤ OYSTER_CAP, 32 м), ящики и терминал (48 м), столбы пузырей (48 м), рыбы (≤ FISH_CAP, 64 м).
//!
//! УДАЛЕНИЕ. Взятое попадает в `Changes.removed[чанк][номер] = время отрастания`, чанк — в `dirty`,
//! пересборка не чаще REBUILDS_PER_FRAME в кадр. Отросло — запись убрана, чанк снова dirty.
//! Копание и постройки (`GroundChanged`, `Placed`) заставляют чанк пересчитать список: номера те же,
//! просто лишнее отсеивается.
//!
//! СОХРАНЕНИЕ. Строки `uw …` в файле мира: только `Changes`. Нет строк — ничего не менялось.
//! Поиск под прицелом: сетка 4 м внутри чанка, проверяются клетки рядом с игроком.

pub mod config;
mod coral;
pub mod data;
mod decor_mesh;
mod fauna;
pub mod flora;
mod garden;
pub mod interact;
mod kelp;
pub mod placement;
mod rock;
pub mod shape;
pub mod vents;
pub mod wrecks;

use crate::chat::chat_closed;
use crate::craft::Placed;
use crate::drops::Aiming;
use crate::nature::Obstacles;
use crate::player::PlayerCamera;
use crate::water::{WATER_Y, is_sea};
use crate::world::{CHUNK, GroundChanged, WORLD_RADIUS, terrain};
use bevy::camera::visibility::NoAutoAabb;
use bevy::input::InputSystems;
use bevy::light::NotShadowCaster;
use bevy::pbr::MaterialPlugin;
use bevy::prelude::*;
use data::*;
use decor_mesh::{UwMaterial, UwMats};
use placement::{Inst, Kind, Seabed};
use std::collections::{HashMap, HashSet};
use wrecks::Sites;

/// Всё, что модуль поставил в мир (для пересоздания мира).
#[derive(Component)]
pub struct UwPiece;

/// Перемешанный генератор случайных чисел.
pub fn dice(seed: u64) -> crate::nature::models::Rng {
    placement::rng(&[seed])
}

/// Кластеры зарослей по чанкам (Update 6.3): для будущих рыб и поиска пути. Заполняет `stream`.
#[derive(Resource, Default, Debug)]
pub struct FloraMap {
    pub clusters: HashMap<IVec2, Vec<placement::Cluster>>,
}

impl FloraMap {
    /// Кластеры, задевающие круг (центр, радиус).
    pub fn near(&self, p: Vec2, r: f32) -> impl Iterator<Item = &placement::Cluster> {
        let lo = ((p - r - 8.0) / CHUNK as f32).floor().as_ivec2();
        let hi = ((p + r + 8.0) / CHUNK as f32).floor().as_ivec2();
        (lo.y..=hi.y)
            .flat_map(move |z| (lo.x..=hi.x).map(move |x| IVec2::new(x, z)))
            .filter_map(|c| self.clusters.get(&c))
            .flatten()
            .filter(move |k| k.center.distance(p) < k.radius + r)
    }

    /// Открытая вода над песком (не внутри кластера): тут рыбам можно плыть низко.
    pub fn is_open(&self, p: Vec3) -> bool {
        self.near(p.xz(), 0.0).all(|k| p.y > k.top)
    }
}

/// Счётчики для отладки.
#[derive(Resource, Default, Debug)]
pub struct Stats {
    pub instances: usize,
    pub fish: usize,
    pub rebuilds: u32,
    /// Пересборок с прошлой печати и наибольшее за кадр.
    pub peak: u32,
}

// ---------- изменения мира ----------

/// Что игрок изменил: только это и сохраняется.
#[derive(Resource, Default, Debug, PartialEq)]
pub struct Changes {
    /// Часы модуля: секунды игры.
    pub clock: f64,
    pub removed: HashMap<IVec2, HashMap<u32, f64>>,
    pub oysters: HashMap<(IVec2, u32), f64>,
    pub crates: HashSet<u32>,
    pub notes: HashSet<u8>,
}

impl Changes {
    pub fn is_removed(&self, chunk: IVec2, id: u32) -> bool {
        self.removed.get(&chunk).is_some_and(|m| m.contains_key(&id))
    }

    pub fn remove(&mut self, chunk: IVec2, id: u32, secs: f64) {
        let until = self.clock + secs;
        self.removed.entry(chunk).or_default().insert(id, until);
    }

    /// Отросшее убрать; вернуть чанки, которым нужна пересборка.
    pub fn regrow(&mut self) -> Vec<IVec2> {
        let now = self.clock;
        let mut out = Vec::new();
        self.removed.retain(|c, m| {
            let was = m.len();
            m.retain(|_, t| *t > now);
            if m.len() != was {
                out.push(*c);
            }
            !m.is_empty()
        });
        self.oysters.retain(|_, t| *t > now);
        out
    }

    pub fn to_lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (c, m) in &self.removed {
            for (id, t) in m {
                out.push(format!("r {} {} {id} {:.1}", c.x, c.y, t - self.clock));
            }
        }
        for ((c, id), t) in &self.oysters {
            out.push(format!("o {} {} {id} {:.1}", c.x, c.y, t - self.clock));
        }
        out.extend(self.crates.iter().map(|c| format!("c {c}")));
        out.extend(self.notes.iter().map(|n| format!("n {n}")));
        out.sort();
        out
    }

    pub fn from_lines(lines: &[String]) -> Self {
        let mut s = Self::default();
        for l in lines {
            let p: Vec<&str> = l.split_whitespace().collect();
            match p[..] {
                [k @ ("r" | "o"), x, z, id, t] => {
                    let (Ok(x), Ok(z), Ok(id), Ok(t)) = (x.parse(), z.parse(), id.parse(), t.parse::<f64>()) else { continue };
                    let c = IVec2::new(x, z);
                    if k == "r" {
                        s.removed.entry(c).or_default().insert(id, t);
                    } else {
                        s.oysters.insert((c, id), t);
                    }
                }
                ["c", id] => s.crates.extend(id.parse::<u32>()),
                ["n", id] => s.notes.extend(id.parse::<u8>().ok().filter(|n| note_text(*n).is_some())),
                _ => {}
            }
        }
        s
    }
}

// ---------- чанки ----------

/// Клетка сетки поиска, м.
const CELL: i32 = 4;
const SIDE: i32 = CHUNK / CELL;

struct ChunkDecor {
    list: Vec<Inst>,
    /// Далеко от камеры: кораллов и ламинарии меньше (`lod.thin_*` в underwater_flora.ron).
    thin: bool,
    cells: Vec<Vec<u16>>,
    vent: Option<Vec3>,
    decor: Option<Entity>,
    kelp: Option<Entity>,
}

#[derive(Resource, Default)]
pub struct Chunks {
    map: HashMap<IVec2, ChunkDecor>,
    queue: Vec<IVec2>,
    /// Пересобрать меш / пересчитать список.
    dirty: Vec<IVec2>,
    stale: Vec<IVec2>,
    last: Option<IVec2>,
}

impl Chunks {
    pub fn mark(&mut self, c: IVec2) {
        if !self.dirty.contains(&c) {
            self.dirty.push(c);
        }
    }

    fn mark_stale(&mut self, c: IVec2) {
        if self.map.contains_key(&c) && !self.stale.contains(&c) {
            self.stale.push(c);
        }
    }

    pub fn vents(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.map.values().filter_map(|c| c.vent)
    }

    pub fn has(&self, c: IVec2, id: u32) -> bool {
        self.map.get(&c).is_some_and(|d| d.list.iter().any(|i| i.id == id))
    }

    /// Предметы в клетках вокруг точки.
    pub fn near(&self, at: Vec3, r: f32, mut f: impl FnMut(IVec2, &Inst)) {
        let lo = ((at.xz() - r) / CELL as f32).floor().as_ivec2();
        let hi = ((at.xz() + r) / CELL as f32).floor().as_ivec2();
        for z in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let c = IVec2::new(x.div_euclid(SIDE), z.div_euclid(SIDE));
                if let Some(d) = self.map.get(&c) {
                    for k in &d.cells[(z.rem_euclid(SIDE) * SIDE + x.rem_euclid(SIDE)) as usize] {
                        f(c, &d.list[*k as usize]);
                    }
                }
            }
        }
    }
}

/// Природные высоты чанка с запасом: расстановка спрашивает их сотни раз.
struct Heights {
    org: IVec2,
    side: i32,
    h: Vec<f32>,
}

impl Heights {
    fn of(chunk: IVec2) -> Self {
        let org = chunk * CHUNK - 2;
        let side = CHUNK + 5;
        let h = (0..side * side).map(|k| terrain::natural_height(org.x + k % side, org.y + k / side)).collect();
        Self { org, side, h }
    }

    fn at(&self, x: f32, z: f32) -> f32 {
        let (x0, z0) = (x.floor(), z.floor());
        let (fx, fz) = (x - x0, z - z0);
        let (i, j) = (x0 as i32 - self.org.x, z0 as i32 - self.org.y);
        let n = |dx: i32, dz: i32| self.h[((j + dz).clamp(0, self.side - 1) * self.side + (i + dx).clamp(0, self.side - 1)) as usize];
        // Диагональ та же, что у меша рельефа.
        if fx >= fz {
            n(0, 0) + (n(1, 0) - n(0, 0)) * fx + (n(1, 1) - n(1, 0)) * fz
        } else {
            n(0, 0) + (n(1, 1) - n(0, 1)) * fx + (n(0, 1) - n(0, 0)) * fz
        }
    }
}

fn natural(x: f32, z: f32) -> f32 {
    // Для редких проверок (места обломков) хватает ближайших узлов.
    let (x0, z0) = (x.floor() as i32, z.floor() as i32);
    let (fx, fz) = (x - x0 as f32, z - z0 as f32);
    let n = terrain::natural_height;
    let a = n(x0, z0) + (n(x0 + 1, z0) - n(x0, z0)) * fx;
    let b = n(x0, z0 + 1) + (n(x0 + 1, z0 + 1) - n(x0, z0 + 1)) * fx;
    a + (b - a) * fz
}

/// Вода над нетронутым дном.
fn wet(x: f32, z: f32) -> Option<f32> {
    let half = crate::world::world_half_size() - 1.0;
    if x.abs() > half || z.abs() > half || !is_sea(x, z) {
        return None;
    }
    let (xi, zi) = (x.floor() as i32, z.floor() as i32);
    let dug = [(0, 0), (1, 0), (0, 1), (1, 1)].iter().any(|(a, b)| terrain::dug_depth(xi + a, zi + b).abs() > 0.02);
    (!dug).then_some(WATER_Y)
}

/// Под землёй дно сверху не рисуется: иначе заросли грузят видеокарту сквозь камень.
fn hide_below(cam: Query<&GlobalTransform, With<PlayerCamera>>, mut roots: Query<&mut Visibility, With<UwPiece>>, mut was: Local<bool>) {
    let below = cam.single().is_ok_and(|t| t.translation().y < crate::camp::mine::MINE_TOP);
    if !below && !*was {
        return;
    }
    *was = below;
    for mut v in &mut roots {
        v.set_if_neq(if below { Visibility::Hidden } else { Visibility::Inherited });
    }
}

fn chunk_of(p: Vec3) -> IVec2 {
    (p.xz() / CHUNK as f32).floor().as_ivec2()
}

fn center(c: IVec2) -> Vec2 {
    (c.as_vec2() + 0.5) * CHUNK as f32
}

fn generate(chunk: IVec2, obstacles: &Obstacles, builds: &[Vec3], avoid: &[(Vec2, f32)]) -> (Vec<Inst>, Vec<placement::Cluster>) {
    let heights = Heights::of(chunk);
    // Камень сверху или рядом, постройка ближе двух метров — занято.
    let free = |p: Vec3, r: f32| {
        obstacles.push_out_at(p.xz(), r, p.y) == p.xz()
            && obstacles.rock_top(p.xz()).is_none_or(|t| t < p.y + 0.02)
            && !crate::camp::layout::near_pier(p.x, p.z, 0.4)
            && builds.iter().all(|b| b.distance(p) > BUILD_CLEAR + r)
    };
    let s = Seabed { seed: terrain::world_seed(), height: &|x, z| heights.at(x, z), water: &wet, free: &free, avoid };
    let (mut list, clusters) = placement::chunk_content(&s, chunk);
    if let Some(v) = ruin_vent(chunk) {
        list.retain(|i| i.kind != Kind::Vent && i.pos.distance(v.pos) > 1.4);
        list.push(v);
    }
    (list, clusters)
}

/// Остаётся ли предмет в дальнем (разреженном) чанке: камни и мелочь — всегда, флора — по номеру.
fn kept_far(i: &Inst, keep: f32) -> bool {
    if i.id < placement::FLORA_ID || i.kind == Kind::Rock {
        return true;
    }
    (placement::hash(&[i.id as u64, 31]) >> 40) as f32 / (1u64 << 24) as f32 <= keep
}

/// Руины и лодка: внутри дно занято ими, заросли начинаются у края.
fn sea_sites() -> Vec<(Vec2, f32)> {
    crate::structures::sites::with(|s| s.list.iter().filter(|x| x.kind.at_sea()).map(|x| (x.pos, 6.8)).collect())
}

/// Источник воздуха у руин этого чанка (вместо случайного): к ним плывут надолго.
fn ruin_vent(chunk: IVec2) -> Option<Inst> {
    let pos = crate::structures::sites::with(|s| {
        s.list
            .iter()
            .filter(|x| x.kind == crate::structures::sites::Kind::Ruins)
            .map(|x| x.to_world(crate::structures::sunken::VENT))
            .find(|p| (p / CHUNK as f32).floor().as_ivec2() == chunk)
    })?;
    let y = natural(pos.x, pos.y);
    (y < WATER_Y - 2.0).then_some(Inst { id: 0xFF_0000, kind: Kind::Vent, variant: 0, pos: Vec3::new(pos.x, y, pos.y), normal: Vec3::Y, yaw: 0.0, size: 1.0 })
}

/// Места обломков мира: один раз на зерно.
fn find_sites(mut sites: ResMut<Sites>, mut obstacles: ResMut<Obstacles>) {
    if sites.ready {
        return;
    }
    sites.ready = true;
    let n = WORLD_RADIUS.div_euclid(WRECK_REGION).max(1);
    let list: Vec<(u32, Vec3)> = {
        let free = |p: Vec3, r: f32| obstacles.push_out_at(p.xz(), r, p.y) == p.xz() && obstacles.rock_top(p.xz()).is_none_or(|t| t < p.y + 0.02);
        // Места ищутся на весь мир сразу: вода по природному рельефу (без масок моря, они дорогие).
        let water = |x: f32, z: f32| crate::water::natural_sea(x, z).then_some(WATER_Y);
        // На руинах кораблей нет.
        let avoid = sea_sites();
        let s = Seabed { seed: terrain::world_seed(), height: &natural, water: &water, free: &free, avoid: &avoid };
        let side = (WRECK_REGION * CHUNK) as f32;
        (-n..n)
            .flat_map(|z| (-n..n).map(move |x| IVec2::new(x, z)))
            // Дальше от центра суша сплошная: моря и обломков нет.
            .filter(|r| ((r.as_vec2() + 0.5) * side).abs().max_element() - side / 2.0 < terrain::NO_SEA_BEYOND)
            .filter_map(|r| placement::wreck_site(&s, r).map(|p| (((r.y + 64) * 128 + r.x + 64) as u32, p)))
            .collect()
    };
    for (id, pos) in list {
        let site = wrecks::make(id, pos);
        wrecks::add_obstacles(&site, &mut obstacles);
        sites.list.push(site);
    }
    debug!("обломков ORION-9: {}", sites.list.len());
}

fn drop_chunk(commands: &mut Commands, d: &ChunkDecor) {
    for e in [d.decor, d.kelp].into_iter().flatten() {
        commands.entity(e).despawn();
    }
}

/// Подгрузка чанков, пересчёт и пересборка мешей с бюджетом на кадр.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn stream(
    mut commands: Commands,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    mut chunks: ResMut<Chunks>,
    changes: Res<Changes>,
    sites: Res<Sites>,
    obstacles: Res<Obstacles>,
    builds: Query<&Transform, Or<(With<Placed>, With<crate::fishing::Basket>)>>,
    mats: Res<UwMats>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut vis: Query<&mut Visibility, With<UwPiece>>,
    mut stats: ResMut<Stats>,
    mut flora: ResMut<FloraMap>,
) {
    let Ok(cam) = cam.single() else { return };
    let lod = config::cfg().lod;
    let eye = cam.translation().xz();
    let here = chunk_of(cam.translation());
    if chunks.last != Some(here) {
        chunks.last = Some(here);
        let far = |c: IVec2| center(c).distance(eye) > lod.kelp_dist + CHUNK as f32;
        chunks.map.retain(|c, d| {
            if far(*c) {
                drop_chunk(&mut commands, d);
                flora.clusters.remove(c);
            }
            !far(*c)
        });
        // Перешёл порог разрежения — пересобрать.
        let flip: Vec<IVec2> = chunks.map.iter().filter(|(c, d)| d.thin != (center(**c).distance(eye) > lod.thin_from)).map(|(c, _)| *c).collect();
        for c in flip {
            if let Some(d) = chunks.map.get_mut(&c) {
                d.thin = !d.thin;
            }
            chunks.mark(c);
        }
        let r = (lod.kelp_dist / CHUNK as f32).ceil() as i32;
        let mut want: Vec<IVec2> = (-r..=r)
            .flat_map(|z| (-r..=r).map(move |x| here + IVec2::new(x, z)))
            .filter(|c| c.min_element() >= -WORLD_RADIUS && c.max_element() < WORLD_RADIUS && center(*c).distance(eye) <= lod.kelp_dist && !chunks.map.contains_key(c))
            .collect();
        // Ближние — в конце: очередь разбирается с хвоста.
        want.sort_by(|a, b| center(*b).distance_squared(eye).total_cmp(&center(*a).distance_squared(eye)));
        chunks.queue = want;
        // Мелочь и кораллы дальше decor_dist не рисуем, ламинарию — дальше.
        for (c, d) in &chunks.map {
            if let Some(mut v) = d.decor.and_then(|e| vis.get_mut(e).ok()) {
                v.set_if_neq(if center(*c).distance(eye) <= lod.decor_dist { Visibility::Inherited } else { Visibility::Hidden });
            }
        }
    }
    if chunks.queue.is_empty() && chunks.stale.is_empty() && chunks.dirty.is_empty() {
        return;
    }
    let start = std::time::Instant::now();
    let spots: Vec<Vec3> = builds.iter().map(|t| t.translation).collect();
    let avoid: Vec<(Vec2, f32)> = sites.list.iter().map(|s| (s.pos.xz(), WRECK_RADIUS)).chain(sea_sites()).collect();
    let mut built = 0;
    loop {
        let next = chunks.stale.pop().or_else(|| chunks.queue.pop());
        let Some(c) = next else { break };
        let (list, clusters) = generate(c, &obstacles, &spots, &avoid);
        flora.clusters.insert(c, clusters);
        let mut cells = vec![Vec::new(); (SIDE * SIDE) as usize];
        for (k, i) in list.iter().enumerate() {
            let l = ((i.pos.xz() - (c * CHUNK).as_vec2()) / CELL as f32).floor().as_ivec2().clamp(IVec2::ZERO, IVec2::splat(SIDE - 1));
            cells[(l.y * SIDE + l.x) as usize].push(k as u16);
        }
        let vent = list.iter().find(|i| i.kind == Kind::Vent).map(|i| i.pos);
        let old = chunks.map.remove(&c);
        let (decor, kelp) = old.map_or((None, None), |o| (o.decor, o.kelp));
        let thin = center(c).distance(eye) > lod.thin_from;
        chunks.map.insert(c, ChunkDecor { list, thin, cells, vent, decor, kelp });
        chunks.mark(c);
        if start.elapsed().as_secs_f32() * 1000.0 > GEN_BUDGET_MS {
            break;
        }
    }
    while built < REBUILDS_PER_FRAME {
        let Some(c) = chunks.dirty.pop() else { break };
        let Some(d) = chunks.map.get_mut(&c) else { continue };
        let empty = d.list.is_empty() && d.decor.is_none() && d.kelp.is_none();
        if empty {
            continue;
        }
        drop_chunk(&mut commands, d);
        let origin = center(c).extend(0.0).xzy();
        let gone = changes.removed.get(&c);
        let keep = if d.thin { lod.thin_keep } else { 1.0 };
        let (decor, kelp) = decor_mesh::chunk_meshes(&d.list, origin, |i| gone.is_none_or(|g| !g.contains_key(&i.id)) && kept_far(i, keep));
        let mut spawn = |g: decor_mesh::Geo, mode: usize, pad: f32, show: bool| {
            (!g.is_empty()).then(|| {
                let (mesh, aabb) = g.build(pad);
                commands
                    .spawn((
                        UwPiece,
                        Mesh3d(meshes.add(mesh)),
                        MeshMaterial3d(mats.0[mode].clone()),
                        Transform::from_translation(origin),
                        if show { Visibility::Inherited } else { Visibility::Hidden },
                        aabb,
                        NoAutoAabb,
                        NotShadowCaster,
                    ))
                    .id()
            })
        };
        d.decor = spawn(decor, 0, 0.6, center(c).distance(eye) <= lod.decor_dist);
        d.kelp = spawn(kelp, 1, 1.8, true);
        built += 1;
    }
    stats.rebuilds += built as u32;
    stats.peak = stats.peak.max(built as u32);
    stats.instances = chunks.map.values().map(|d| d.list.len()).sum();
}

/// Настройки флоры перечитаны: всё вокруг пересчитать и пересобрать.
fn restream(flora: Res<config::Flora>, mut chunks: ResMut<Chunks>, mut map: ResMut<FloraMap>) {
    if !flora.is_changed() || flora.is_added() {
        return;
    }
    let all: Vec<IVec2> = chunks.map.keys().copied().collect();
    for c in all {
        chunks.mark_stale(c);
    }
    map.clusters.clear();
}

/// Копание и постройки меняют, где что может стоять.
fn watch(
    mut dug: MessageReader<GroundChanged>,
    added: Query<&Transform, Added<Placed>>,
    mut gone: RemovedComponents<Placed>,
    mut chunks: ResMut<Chunks>,
) {
    for d in dug.read() {
        for c in &d.0 {
            chunks.mark_stale(*c);
        }
    }
    for tf in &added {
        // До двух метров — может задеть соседний чанк.
        for (x, z) in [(-2.0, -2.0), (2.0, -2.0), (-2.0, 2.0), (2.0, 2.0)] {
            chunks.mark_stale(chunk_of(tf.translation + Vec3::new(x, 0.0, z)));
        }
    }
    if gone.read().count() > 0 {
        let all: Vec<IVec2> = chunks.map.keys().copied().collect();
        for c in all {
            chunks.mark_stale(c);
        }
    }
}

/// Часы и отрастание: раз в секунду.
fn regrow(time: Res<Time>, mut changes: ResMut<Changes>, mut chunks: ResMut<Chunks>, mut acc: Local<f32>) {
    *acc += time.delta_secs();
    if *acc < 1.0 {
        return;
    }
    changes.clock += std::mem::take(&mut *acc) as f64;
    for c in changes.regrow() {
        chunks.mark(c);
    }
}

// ---------- мир и сохранение ----------

/// Мир пересоздан: всё заново (`regen`).
pub fn reset(world: &mut World) {
    let list: Vec<Entity> = world.query_filtered::<Entity, With<UwPiece>>().iter(world).collect();
    for e in list {
        if let Ok(e) = world.get_entity_mut(e) {
            e.despawn();
        }
    }
    *world.resource_mut::<Chunks>() = default();
    *world.resource_mut::<Sites>() = default();
    *world.resource_mut::<Changes>() = default();
    world.resource_mut::<fauna::Shoals>().clear();
}

pub fn save_lines(world: &World) -> Vec<String> {
    world.resource::<Changes>().to_lines()
}

/// Загружено сохранение: изменения и пересборка того, что уже стоит.
pub fn load(world: &mut World, lines: &[String]) {
    *world.resource_mut::<Changes>() = Changes::from_lines(lines);
    let mut chunks = world.resource_mut::<Chunks>();
    let all: Vec<IVec2> = chunks.map.keys().copied().collect();
    for c in all {
        chunks.mark(c);
    }
    // Ящики появятся заново с нужным видом.
    let crates: Vec<Entity> = world.query_filtered::<Entity, With<wrecks::Crate>>().iter(world).collect();
    for e in crates {
        world.despawn(e);
    }
}

pub struct UnderwaterContentPlugin;

impl Plugin for UnderwaterContentPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<UwMaterial>::default())
            .init_resource::<Changes>()
            .init_resource::<Chunks>()
            .init_resource::<Sites>()
            .init_resource::<Stats>()
            .init_resource::<FloraMap>()
            .init_resource::<config::Flora>()
            .init_resource::<fauna::Shoals>()
            .init_resource::<interact::Aimed>()
            .init_resource::<interact::Dice>()
            .init_resource::<vents::InPlume>()
            .init_resource::<wrecks::NoteUi>()
            .add_message::<vents::PlumeEntered>()
            .add_systems(Startup, (config::setup.before(decor_mesh::setup), decor_mesh::setup, vents::setup, interact::setup, fauna::setup, flora::setup))
            .add_systems(PostStartup, wrecks::setup)
            .add_systems(PreUpdate, wrecks::gate.after(InputSystems))
            .add_systems(
                Update,
                (
                    (config::reload, find_sites, watch, regrow.run_if(crate::menu::playing), restream, stream, decor_mesh::sync).chain(),
                    garden::command.after(stream),
                    (vents::stream, wrecks::stream, interact::stream_oysters, interact::animate_oysters, fauna::update.run_if(crate::sky::ticking), flora::lilies).after(stream),
                    vents::breathe.before(crate::survival::SurvivalSystems),
                    (interact::aim, interact::aim_oysters, wrecks::aim).in_set(Aiming),
                    (interact::act, interact::open_oyster, wrecks::act)
                        .run_if(crate::menu::playing)
                        .run_if(chat_closed)
                        .run_if(crate::inventory::inventory_closed)
                        .after(Aiming),
                    wrecks::draw_note,
                    hide_below.after(stream),
                ),
            );
        #[cfg(debug_assertions)]
        app.add_systems(Update, debug::keys);
    }
}

/// Отладка: цифровой блок 1/2/3 — к мелкому, среднему, глубокому дну; 4 — обломки под ногами;
/// 5 — к источнику; 0 — счётчики в лог. То же командой /uw (для снимков).
#[cfg(debug_assertions)]
mod debug {
    use super::*;
    use crate::chat::ChatCommand;
    use crate::player::Player;

    /// Ближайшая к игроку точка полосы.
    fn find(from: Vec3, band: usize) -> Option<Vec3> {
        // Ищем в 400 м вокруг: на весь мир 4 км это слишком долго.
        let half = 400;
        let (px, pz) = (from.x as i32, from.z as i32);
        let mut want = [0.0; 3];
        want[band] = 1.0;
        let mut best: Option<(f32, Vec3)> = None;
        for z in (pz - half..pz + half).step_by(4) {
            for x in (px - half..px + half).step_by(4) {
                let (x, z) = (x as f32, z as f32);
                let y = terrain::surface_y(x, z);
                if !is_sea(x, z) || WATER_Y - y < 1.0 || placement::band_weight(WATER_Y - y, x, z, terrain::world_seed(), &want) < 0.8 {
                    continue;
                }
                let p = Vec3::new(x, y, z);
                let d = p.distance(from);
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, p));
                }
            }
        }
        best.map(|b| b.1)
    }

    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    pub fn keys(
        keys: Res<ButtonInput<KeyCode>>,
        mut cmds: MessageReader<ChatCommand>,
        (chunks, mut sites, mut stats): (Res<Chunks>, ResMut<Sites>, ResMut<Stats>),
        mut obstacles: ResMut<Obstacles>,
        mut player: Query<(&mut Player, &mut Transform)>,
        pieces: Query<(), With<UwPiece>>,
        (time, mut chat): (Res<Time>, ResMut<crate::chat::ChatState>),
    ) {
        let mut what: Option<String> = None;
        for (k, name) in [(KeyCode::Numpad1, "shallow"), (KeyCode::Numpad2, "mid"), (KeyCode::Numpad3, "deep"), (KeyCode::Numpad4, "wreck"), (KeyCode::Numpad5, "vent"), (KeyCode::Numpad0, "stats")] {
            if keys.just_pressed(k) {
                what = Some(name.into());
            }
        }
        for ChatCommand(c) in cmds.read() {
            if let Some(w) = c.strip_prefix("uw ") {
                what = Some(w.trim().into());
            }
        }
        let Some(what) = what else { return };
        let Ok((mut p, mut tf)) = player.single_mut() else { return };
        let from = tf.translation;
        let mut go = |at: Option<Vec3>, up: f32| {
            if let Some(at) = at {
                tf.translation = at + Vec3::Y * up;
                p.reset_motion();
            }
        };
        match what.as_str() {
            w if w.starts_with("garden") => {}
            "shallow" => go(find(from, 0), 0.2),
            "mid" => go(find(from, 1), 0.8),
            "deep" => go(find(from, 2), 1.0),
            "vent" => go(chunks.vents().next().or_else(|| find(from, 2)), 0.3),
            "site" => go(sites.list.first().map(|s| s.pos), 1.5),
            "wreck" => {
                if let Some(at) = find(from, 2) {
                    let site = wrecks::make(1_000_000 + sites.list.len() as u32, at);
                    wrecks::add_obstacles(&site, &mut obstacles);
                    sites.list.push(site);
                    go(Some(at + Vec3::new(0.0, 0.0, 7.0)), 1.5);
                }
            }
            _ => {
                // Где что искать (для снимков).
                for (name, at) in [("shallow", find(from, 0)), ("mid", find(from, 1)), ("deep", find(from, 2)), ("vent", chunks.vents().next()), ("site", sites.list.first().map(|s| s.pos))] {
                    info!("место {name}: {at:?}");
                }
                for kind in [Kind::Starfish, Kind::Kelp, Kind::Coral, Kind::Oyster] {
                    let best = chunks.map.values().max_by_key(|d| d.list.iter().filter(|i| i.kind == kind).count());
                    let of: Vec<Vec3> = best.map(|d| d.list.iter().filter(|i| i.kind == kind).map(|i| i.pos).collect()).unwrap_or_default();
                    info!("гуще всего {kind:?}: {} шт., {:?}", of.len(), of.iter().take(4).collect::<Vec<_>>());
                }
                let msg = format!(
                    "дно: чанков {}, сущностей {}, предметов {}, рыб {}, пересборок {} (до {} в кадр), обломков {}",
                    chunks.map.len(),
                    pieces.iter().count(),
                    stats.instances,
                    stats.fish,
                    stats.rebuilds,
                    stats.peak,
                    sites.list.len()
                );
                info!("{msg}");
                if let Some((c, d)) = chunks.map.iter().max_by_key(|(_, d)| d.list.len()) {
                    info!("самый густой чанк {c}: {} предметов, сущностей {}", d.list.len(), d.decor.iter().count() + d.kelp.iter().count());
                }
                chat.reply(msg, time.elapsed_secs());
                stats.rebuilds = 0;
                stats.peak = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(c: &Changes) -> Vec<String> {
        c.to_lines()
    }

    #[test]
    fn removal_and_regrow() {
        let mut c = Changes::default();
        let ch = IVec2::new(-2, 3);
        c.remove(ch, 7, KELP_REGROW);
        c.remove(ch, 9, PEBBLE_REGROW);
        c.oysters.insert((ch, 1), PEARL_REGROW);
        assert!(c.is_removed(ch, 7) && !c.is_removed(ch, 8) && !c.is_removed(IVec2::ZERO, 7));
        c.clock = KELP_REGROW - 1.0;
        assert!(c.regrow().is_empty());
        c.clock = KELP_REGROW + 1.0;
        assert_eq!(c.regrow(), vec![ch]);
        assert!(!c.is_removed(ch, 7) && c.is_removed(ch, 9));
        c.clock = PEARL_REGROW + 1.0;
        assert_eq!(c.regrow(), vec![ch]);
        assert!(c.removed.is_empty() && c.oysters.is_empty());
    }

    #[test]
    fn changes_survive_a_round_trip() {
        let mut c = Changes { clock: 100.0, ..default() };
        c.remove(IVec2::new(-2, 3), 7, 55.5);
        c.remove(IVec2::new(0, 0), 65_794, 1200.0);
        c.oysters.insert((IVec2::new(1, -8), 3), 400.0);
        c.crates.extend([5, 33]);
        c.notes.insert(2);
        let back = Changes::from_lines(&lines(&c));
        assert_eq!(lines(&back), lines(&c));
        assert_eq!(back.removed[&IVec2::new(-2, 3)][&7], 55.5);
        assert_eq!((back.crates.len(), back.notes.len(), back.oysters[&(IVec2::new(1, -8), 3)]), (2, 1, 300.0));
        // Старое сохранение и мусор.
        assert_eq!(Changes::from_lines(&[]), Changes::default());
        assert_eq!(Changes::from_lines(&["r x".into(), "z 1".into(), "n 99".into()]), Changes::default());
    }

    #[test]
    fn rebuild_skips_removed() {
        let i = |id| Inst { id, kind: Kind::Pebble, variant: id, pos: Vec3::ZERO, normal: Vec3::Y, yaw: 0.0, size: 1.0 };
        let list = [i(1), i(2)];
        let (all, _) = decor_mesh::chunk_meshes(&list, Vec3::ZERO, |_| true);
        let (one, _) = decor_mesh::chunk_meshes(&list, Vec3::ZERO, |i| i.id != 1);
        assert_eq!(all.len(), one.len() * 2);
    }
}
