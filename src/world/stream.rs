//! Подгрузка мира чанками вокруг игрока (большой мир, шаг 2).
//!
//! Рельеф, трава и природа чанка строятся из зерна в фоне (`AsyncComputeTaskPool`), готовое
//! ставится в мир по нескольку чанков за кадр. Чанки дальше `UNLOAD_DIST` выгружаются.
//! Нетронутое не хранится: при новой подгрузке генератор строит его заново. Правки рельефа
//! живут в `terrain` (копание), правки природы — в `nature::NatureEdits` (туда их пишет выгрузка).

use super::{CHUNK, ChunkOf, TerrainChunk, TerrainMat, WORLD_RADIUS, build_chunk_mesh};
use crate::nature::{self, GrassCuts, GrassMeshes, NatureEdits, NatureKit, NatureMats, Obstacles, Pieces, PlanIdx, Placed, Solid, Unloaded};
use crate::player::Player;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, futures::check_ready};
use std::collections::{HashMap, HashSet};

/// Чанк грузится, если его ближний край ближе этого к игроку (туман кончается на 230 м).
pub const LOAD_DIST: f32 = 240.0;
/// Выгружается дальше этого (запас, чтобы на границе чанки не мигали туда-сюда).
pub const UNLOAD_DIST: f32 = 290.0;
/// Ближе этого чанк строится сразу в этом же кадре (под ногами пусто быть не должно).
const NOW_DIST: f32 = 48.0;
/// Сколько чанков одновременно строится в фоне и сколько готовых ставится за кадр.
const MAX_TASKS: usize = 8;
const PER_FRAME: usize = 3;

/// Что построил фон для одного чанка. У дальнего чанка за стеной только грубый рельеф.
pub struct Built {
    chunk: IVec2,
    terrain: Mesh,
    grass: Option<GrassMeshes>,
    plan: Vec<Placed>,
    water: Option<Mesh>,
    /// Речки и пруды Янтарного Леса.
    /// Вода речек и прудов чанка и растения на их дне.
    brook: Option<(Mesh, Option<super::brooks::Plants>)>,
    far: bool,
}

/// Загруженные чанки и те, что строятся.
#[derive(Resource, Default)]
pub struct Stream {
    /// Загруженный чанк и ключи объектов, которые в нём поставлены.
    chunks: HashMap<IVec2, Vec<u64>>,
    tasks: HashMap<IVec2, Task<Built>>,
}

impl Stream {
    pub fn loaded(&self, c: IVec2) -> bool {
        self.chunks.contains_key(&c)
    }

    /// Чанк загружен или выгружен (для тестов соседей).
    #[cfg(test)]
    pub fn mark(&mut self, c: IVec2, on: bool) {
        if on {
            self.chunks.insert(c, Vec::new());
        } else {
            self.chunks.remove(&c);
        }
    }

    /// Загруженные чанки (без дальних за стеной).
    pub fn loaded_chunks(&self) -> impl Iterator<Item = IVec2> + '_ {
        self.chunks.keys().copied().filter(|c| in_world(*c))
    }

    /// Все чанки мира ближе `dist` к точке уже стоят (для экрана загрузки).
    pub fn ready_around(&self, at: Vec2, dist: f32) -> bool {
        let me = (at / CHUNK as f32).floor().as_ivec2();
        let r = (dist / CHUNK as f32).ceil() as i32 + 1;
        (me.y - r..=me.y + r).all(|z| {
            (me.x - r..=me.x + r).all(|x| {
                let c = IVec2::new(x, z);
                !super::edge::in_ring(c) || chunk_dist(c, at) >= dist.min(LOAD_DIST) || self.chunks.contains_key(&c)
            })
        })
    }

    /// Ключи объектов загруженных чанков (что сейчас должно стоять в мире, если не срублено).
    pub fn planted(&self) -> impl Iterator<Item = u64> + '_ {
        self.chunks.values().flatten().copied()
    }
}

/// Расстояние от точки до ближнего края чанка по горизонтали.
fn chunk_dist(c: IVec2, p: Vec2) -> f32 {
    let min = (c * CHUNK).as_vec2();
    let max = min + Vec2::splat(CHUNK as f32);
    p.clamp(min, max).distance(p)
}

fn in_world(c: IVec2) -> bool {
    c.min_element() >= -WORLD_RADIUS && c.max_element() < WORLD_RADIUS
}

/// Строит чанк целиком (в фоне или сразу).
fn build(c: IVec2, cuts: Vec<Vec3>) -> Built {
    if !in_world(c) {
        return Built { chunk: c, terrain: super::edge::far_chunk_mesh(c), grass: None, plan: Vec::new(), water: None, brook: None, far: true };
    }
    Built {
        chunk: c,
        terrain: build_chunk_mesh(c),
        grass: Some(nature::grass_chunk(c, &cuts)),
        plan: nature::plan_chunk(c),
        water: crate::water::water_chunk_mesh(c),
        brook: super::brooks::chunk_mesh(c).map(|w| (w, super::brooks::chunk_plants(c, &cuts))),
        far: false,
    }
}

/// Режим снимков: весь круг загрузки строится сразу, чтобы кадр был полным с первого раза.
/// `DREAMORE_STREAM_ASYNC=1` оставляет фон и в снимках (проверка самой подгрузки).
fn all_now() -> bool {
    std::env::var_os("DREAMORE_SHOT").is_some() && std::env::var_os("DREAMORE_STREAM_ASYNC").is_none()
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn stream_chunks(
    mut commands: Commands,
    mut stream: ResMut<Stream>,
    player: Query<&Transform, With<Player>>,
    cuts: Res<GrassCuts>,
    edits: Res<NatureEdits>,
    kit: Option<Res<NatureKit>>,
    mats: Option<Res<NatureMats>>,
    (terrain_mat, water_mat, edge_mat, brook_mat): (Option<Res<TerrainMat>>, Option<Res<crate::water::WaterHandle>>, Option<Res<super::edge::EdgeMat>>, Option<Res<super::brooks::BrookMat>>),
    mut obstacles: ResMut<Obstacles>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let (Some(kit), Some(mats), Some(terrain_mat), Some(edge_mat)) = (kit, mats, terrain_mat, edge_mat) else {
        return;
    };
    let Ok(ptf) = player.single() else {
        return;
    };
    let at = ptf.translation.xz();
    let r = (UNLOAD_DIST / CHUNK as f32).ceil() as i32 + 1;
    let me = (at / CHUNK as f32).floor().as_ivec2();
    let now = all_now();

    // Какие чанки нужны, ближние первыми.
    let mut want: Vec<(f32, IVec2)> = Vec::new();
    for z in me.y - r..=me.y + r {
        for x in me.x - r..=me.x + r {
            let c = IVec2::new(x, z);
            let d = chunk_dist(c, at);
            if super::edge::in_ring(c) && d < LOAD_DIST && !stream.chunks.contains_key(&c) {
                want.push((d, c));
            }
        }
    }
    want.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut ready: Vec<Built> = Vec::new();
    // Под ногами — сразу, в этом кадре (и всё, если это снимок).
    let near: Vec<(IVec2, Vec<Vec3>)> = want.iter().filter(|(d, _)| *d < NOW_DIST || now).map(|&(_, c)| (c, cuts.0.get(&c).cloned().unwrap_or_default())).collect();
    for (c, _) in &near {
        stream.tasks.remove(c);
    }
    ready.extend(crate::par::map(near, |(c, cuts)| build(c, cuts)));
    // Остальное — в фон.
    let pool = AsyncComputeTaskPool::get();
    // Окна ещё не видно — потоки фона заняты целиком; в игре кадру оставлено столько же ядер, как раньше.
    let limit = if crate::window_mode::shown() { MAX_TASKS.min(crate::par::background() + 1) } else { MAX_TASKS };
    for &(d, c) in &want {
        if stream.tasks.len() >= limit {
            break;
        }
        if d < NOW_DIST || now || stream.tasks.contains_key(&c) {
            continue;
        }
        let list = cuts.0.get(&c).cloned().unwrap_or_default();
        stream.tasks.insert(c, pool.spawn(async move { build(c, list) }));
    }
    // Готовое из фона: ближние первыми, не больше PER_FRAME за кадр.
    let mut order: Vec<IVec2> = stream.tasks.keys().copied().collect();
    order.sort_by(|a, b| chunk_dist(*a, at).total_cmp(&chunk_dist(*b, at)));
    let mut taken = 0;
    for c in order {
        if taken >= PER_FRAME {
            break;
        }
        if let Some(b) = stream.tasks.get_mut(&c).and_then(check_ready) {
            stream.tasks.remove(&c);
            ready.push(b);
            taken += 1;
        }
    }

    for b in ready {
        if stream.chunks.contains_key(&b.chunk) {
            continue;
        }
        let c = b.chunk;
        if b.far {
            super::edge::spawn_far(&mut commands, &mut meshes, &edge_mat, c, b.terrain);
            stream.chunks.insert(c, Vec::new());
            continue;
        }
        if let (Some(w), Some(mat)) = (b.water, water_mat.as_ref()) {
            crate::water::spawn_water_chunk(&mut commands, &mut meshes, mat, c, w);
        }
        if let (Some((w, plants)), Some(mat)) = (b.brook, brook_mat.as_ref()) {
            super::brooks::spawn_chunk(&mut commands, &mut meshes, mat, c, w, plants);
        }
        commands.spawn((
            Mesh3d(meshes.add(b.terrain)),
            MeshMaterial3d(terrain_mat.0.clone()),
            Transform::from_xyz((c.x * CHUNK) as f32, 0.0, (c.y * CHUNK) as f32),
            TerrainChunk(c),
            ChunkOf(c),
        ));
        if let Some(grass) = b.grass {
            nature::spawn_grass(&mut commands, &mut meshes, c, grass, &mats.trunk, &mats.grass);
        }
        let mut keys = Vec::with_capacity(b.plan.len());
        for p in &b.plan {
            if nature::spawn_placed(&mut commands, &kit, &mut obstacles, &edits, c, p).is_some() {
                keys.push(p.key);
            }
        }
        stream.chunks.insert(c, keys);
    }

    // Задачи для чанков, которые уже не нужны (игрок ушёл), бросаем.
    stream.tasks.retain(|c, _| chunk_dist(*c, at) < UNLOAD_DIST);
}

/// Выгружает далёкие чанки. Срубленное и отбитое запоминается в `NatureEdits`.
#[allow(clippy::type_complexity)]
pub fn unload_chunks(
    mut commands: Commands,
    mut stream: ResMut<Stream>,
    player: Query<&Transform, With<Player>>,
    things: Query<(Entity, &ChunkOf, Option<&PlanIdx>, Option<&Solid>, Option<&Pieces>, &Transform)>,
    mut edits: ResMut<NatureEdits>,
    mut unloaded: ResMut<Unloaded>,
    mut obstacles: ResMut<Obstacles>,
) {
    let Ok(ptf) = player.single() else {
        return;
    };
    let at = ptf.translation.xz();
    let far: HashSet<IVec2> = stream.chunks.keys().copied().filter(|c| chunk_dist(*c, at) > UNLOAD_DIST).collect();
    if far.is_empty() {
        return;
    }
    let mut alive: HashSet<u64> = HashSet::new();
    for (e, of, idx, solid, pieces, tf) in &things {
        if !far.contains(&of.0) {
            continue;
        }
        if let Some(i) = idx {
            alive.insert(i.0);
            if let Some(p) = pieces
                && p.mask != p.full
            {
                edits.masks.insert(i.0, p.mask);
            }
            unloaded.0.insert(e);
        }
        if let Some(id) = solid.and_then(|s| s.obstacle) {
            obstacles.remove(id, tf.translation.xz());
        }
        commands.entity(e).despawn();
    }
    debug!("выгружено чанков: {}, осталось {}", far.len(), stream.chunks.len() - far.len());
    for c in far {
        if let Some(keys) = stream.chunks.remove(&c) {
            edits.removed.extend(keys.into_iter().filter(|k| !alive.contains(k)));
        }
    }
}

/// Убрать всё подгруженное (новый мир, загрузка сохранения): чанки построятся заново.
pub fn reset(world: &mut World) {
    let list: Vec<(Entity, Option<u32>, Vec2)> = world
        .query_filtered::<(Entity, Option<&Solid>, &Transform), With<ChunkOf>>()
        .iter(world)
        .map(|(e, s, tf)| (e, s.and_then(|s| s.obstacle), tf.translation.xz()))
        .collect();
    for (e, obstacle, at) in list {
        if let Some(id) = obstacle {
            world.resource_mut::<Obstacles>().remove(id, at);
        }
        if let Ok(ent) = world.get_entity_mut(e) {
            ent.despawn();
        }
    }
    *world.resource_mut::<Stream>() = Stream::default();
}

/// Ключи срубленного и маски отбитых глыб на сейчас: выгруженное из `NatureEdits`,
/// загруженное — по тому, что стоит в мире.
pub fn nature_state(world: &mut World) -> (Vec<u64>, Vec<(u64, u32)>) {
    let edits = world.resource::<NatureEdits>().clone();
    let alive: HashMap<u64, Option<(u32, u32)>> = world
        .query::<(&PlanIdx, Option<&Pieces>)>()
        .iter(world)
        .map(|(i, p)| (i.0, p.map(|p| (p.mask, p.full))))
        .collect();
    let stream = world.resource::<Stream>();
    let mut removed: HashSet<u64> = edits.removed.clone();
    let mut masks: HashMap<u64, u32> = edits.masks.clone();
    for k in stream.planted() {
        match alive.get(&k) {
            None => {
                removed.insert(k);
                masks.remove(&k);
            }
            Some(Some((m, full))) if m != full => {
                masks.insert(k, *m);
            }
            Some(_) => {
                masks.remove(&k);
            }
        }
    }
    let mut removed: Vec<u64> = removed.into_iter().collect();
    removed.sort_unstable();
    let mut masks: Vec<(u64, u32)> = masks.into_iter().collect();
    masks.sort_unstable();
    (removed, masks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_resource::<Stream>()
            .init_resource::<GrassCuts>()
            .init_resource::<NatureEdits>()
            .init_resource::<Unloaded>()
            .init_resource::<Obstacles>()
            .insert_resource(NatureKit::for_test())
            .insert_resource(NatureMats { trunk: Handle::default(), grass: Handle::default() })
            .insert_resource(TerrainMat(Handle::default()))
            .insert_resource(super::super::edge::EdgeMat(Handle::default()))
            .add_systems(Update, (unload_chunks, stream_chunks).chain());
        app.world_mut().spawn((Player::at_rest(), Transform::from_xyz(0.5, 20.0, 0.5)));
        app
    }

    /// Крутит кадры, пока фон не достроит всё нужное.
    fn settle(app: &mut App) {
        for _ in 0..2000 {
            app.update();
            if app.world().resource::<Stream>().tasks.is_empty() {
                app.update();
                if app.world().resource::<Stream>().tasks.is_empty() {
                    return;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("фон не достроил чанки");
    }

    fn move_player(app: &mut App, to: Vec3) {
        let w = app.world_mut();
        let mut q = w.query_filtered::<&mut Transform, With<Player>>();
        q.single_mut(w).unwrap().translation = to;
    }

    #[test]
    fn chunks_load_unload_and_remember_chopped() {
        let _seed = crate::world::terrain::lock_seed(0);
        let mut app = app();
        settle(&mut app);
        let loaded = app.world().resource::<Stream>().chunks.len();
        let r = (LOAD_DIST / CHUNK as f32) as usize;
        assert!(loaded > r * r, "загружено {loaded}");
        // Срубить одну пальму у появления.
        let w = app.world_mut();
        let (e, key) = w
            .query::<(Entity, &PlanIdx, &Solid)>()
            .iter(w)
            .filter(|(_, _, s)| s.kind == nature::Kind::Palm)
            .map(|(e, i, _)| (e, i.0))
            .next()
            .expect("пальма рядом");
        w.despawn(e);
        let before = w.query::<&ChunkOf>().iter(w).count();
        assert!(before > 0);

        // Уйти в другой угол мира: старые чанки выгружаются, срубленное запоминается.
        move_player(&mut app, Vec3::new(240.0, 20.0, 240.0));
        settle(&mut app);
        let st = app.world().resource::<Stream>();
        assert!(!st.loaded(IVec2::new(-4, -4)), "дальний чанк остался");
        assert!(st.loaded(IVec2::new(7, 7)));
        assert!(app.world().resource::<NatureEdits>().removed.contains(&key));

        // Вернуться: пальма не выросла заново, остальное на месте.
        move_player(&mut app, Vec3::new(0.5, 20.0, 0.5));
        settle(&mut app);
        let w = app.world_mut();
        assert!(w.query::<&PlanIdx>().iter(w).all(|i| i.0 != key), "срубленная пальма вернулась");
        let (gone, _) = nature_state(app.world_mut());
        assert!(gone.contains(&key));
        // Ничего не задвоилось: у каждого загруженного чанка ровно один рельеф,
        // а лишние чанки — только из запасной полосы между LOAD_DIST и UNLOAD_DIST.
        let st = app.world().resource::<Stream>();
        let chunks: Vec<IVec2> = st.chunks.keys().copied().collect();
        assert!(chunks.iter().all(|c| chunk_dist(*c, Vec2::splat(0.5)) <= UNLOAD_DIST));
        let w = app.world_mut();
        let mut terr: Vec<IVec2> = w.query::<&TerrainChunk>().iter(w).map(|t| t.0).collect();
        terr.sort_by_key(|c| (c.y, c.x));
        terr.dedup();
        assert_eq!(terr.len(), chunks.len());
        let keys: Vec<u64> = w.query::<&PlanIdx>().iter(w).map(|i| i.0).collect();
        let uniq: HashSet<u64> = keys.iter().copied().collect();
        assert_eq!(uniq.len(), keys.len(), "объект задвоился");
        let _ = (before, loaded);
    }
}
