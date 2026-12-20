//! Вода: сетка над низинами, свой шейдер (assets/shaders/water.wesl) и камера отражений.
//! Все крутилки — в ресурсе `WaterSettings`, их можно менять без правки шейдера.
//! Вода читает картинку сцены за собой (screen-space transmission): дно преломляется и тонет в толще воды.
//!
//! Отражения: вторая камера в половинном разрешении снимает мир зеркально относительно воды.
//! Небо у нас из мешей (купол, облака), а не cubemap, поэтому environment map не отразил бы облака и скалы.
//! Глубина: depth prepass камеры игрока (цвет, пена у берега и у любых предметов в воде).
//! В цвете вершин лежит глубина рельефа: ею гасятся волны у берега и она же запасной вариант.

use crate::player::PlayerCamera;
use crate::sky::{FOG_END, FOG_START, SkyState, mix3, srgb};
use crate::world::{CHUNK, WORLD_RADIUS, terrain};
use std::collections::HashMap;
use std::sync::Arc;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::ImageSampler;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{
    DistanceFog, FogFalloff, Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError, TextureFormat,
};
use bevy::render::view::Msaa;
use bevy::shader::ShaderRef;
use bevy::transform::TransformSystems;

/// Уровень поверхности воды.
pub const WATER_Y: f32 = crate::world::SEA_LEVEL as f32 + 0.6;
/// Насколько выше уровня воды ещё строится сетка: дыхание моря + накат + волны.
const SHORE_REACH: f32 = 0.8;
/// Слой рендера воды: его видит камера игрока, но не камера отражений.
pub const WATER_LAYER: usize = 2;
/// Тело игрока: его видит только камера отражений.
pub const BODY_LAYER: usize = 3;

/// Настройки внешнего вида воды. Цвета в sRGB.
#[derive(Resource, Clone)]
pub struct WaterSettings {
    /// Каким цветом светится толстый слой воды (рассеяние).
    pub scatter_color: [f32; 3],
    /// Как быстро толща воды набирает этот цвет, на метр.
    pub scatter_per_meter: f32,
    /// Поглощение на метр по каналам R, G, B: красный гаснет первым, поэтому вода бирюзовая.
    pub absorb_rgb: [f32; 3],
    /// Общий множитель поглощения: больше — вода мутнее и темнее.
    pub absorb_strength: f32,
    pub foam_color: [f32; 3],
    /// Ширина пены у берега по вертикальной глубине, м.
    pub foam_width: f32,
    pub foam_speed: f32,
    pub wave_height: f32,
    pub wave_speed: f32,
    /// Сила мелкой ряби.
    pub ripple_strength: f32,
    /// Насколько волны искажают дно.
    pub refraction: f32,
    pub caustics_size: f32,
    pub caustics_speed: f32,
    pub caustics_brightness: f32,
    pub caustics_depth: f32,
    pub reflection_strength: f32,
    pub sun_glint: f32,
    /// Насколько весь уровень воды поднимается и опускается, м.
    pub tide_height: f32,
    /// Период этого «дыхания», с.
    pub tide_period: f32,
    /// Насколько волна забегает на берег, м по высоте.
    pub swash_height: f32,
    /// Период наката у берега, с.
    pub swash_period: f32,
    /// Высота волн в прудах и речках Янтарного Леса (масштаб, как `wave_height`).
    pub pond_wave_height: f32,
    /// Цвет толщи прудов и речек Янтарного Леса (бирюзовый, просьба 2026-12-11) и как быстро он набирается, на метр.
    pub pond_scatter_color: [f32; 3],
    pub pond_scatter_per_meter: f32,
    /// Поглощение в прудах: сильнее гасит красный, чтобы рыжее дно не делало воду бурой.
    pub pond_absorb_rgb: [f32; 3],
    pub pond_absorb_strength: f32,
}

impl Default for WaterSettings {
    fn default() -> Self {
        Self {
            scatter_color: [0.02, 0.38, 0.52],
            scatter_per_meter: 0.22,
            absorb_rgb: [0.45, 0.075, 0.05],
            absorb_strength: 1.0,
            foam_color: [0.92, 0.98, 1.0],
            foam_width: 0.14,
            foam_speed: 1.3,
            wave_height: 0.35,
            wave_speed: 1.0,
            ripple_strength: 1.0,
            refraction: 0.035,
            caustics_size: 1.3,
            caustics_speed: 0.9,
            caustics_brightness: 0.4,
            caustics_depth: 2.5,
            reflection_strength: 1.0,
            sun_glint: 1.0,
            tide_height: 0.18,
            tide_period: 9.0,
            swash_height: 0.22,
            swash_period: 4.5,
            pond_wave_height: 0.12,
            // Бирюзовый. Пруд мелкий (<1 м), поэтому цвет набирается в 2,5 раза быстрее моря:
            // с морскими 0.22/м светлый песок дна делал воду молочной (2026-12-12), а с 0.9/м и
            // поглощением 1.6 (2026-12-11) вода мутнела до «пластилина».
            // 2026-12-12c, этап D: пруды стали глубже (0,9–1,4 м), и прежний [0.06, 0.62, 0.58]
            // светился бирюзовой плёнкой; темнее — вода читается как толща, а не подсветка дна.
            pond_scatter_color: [0.03, 0.36, 0.36],
            pond_scatter_per_meter: 0.55,
            pond_absorb_rgb: [0.45, 0.075, 0.05],
            pond_absorb_strength: 2.5,
        }
    }
}

pub const MAX_RIPPLES: usize = 16;

/// Круги на воде от игрока и всплесков. Рисуются в шейдере воды, поэтому не вылезают на берег.
#[derive(Resource, Default)]
pub struct WaterRipples {
    /// (центр, возраст в секундах, сила)
    list: Vec<(Vec2, f32, f32)>,
}

impl WaterRipples {
    pub fn add(&mut self, at: Vec2, strength: f32) {
        if self.list.len() >= MAX_RIPPLES {
            self.list.remove(0);
        }
        self.list.push((at, 0.0, strength));
    }
}

/// То же, что WaterSettings плюс небо и круги, в виде для шейдера. Порядок полей как в water.wesl.
#[derive(ShaderType, Clone, Default)]
struct WaterUniform {
    scatter: Vec4,
    absorb: Vec4,
    foam: Vec4,
    waves: Vec4,
    caustics: Vec4,
    look: Vec4,
    sky: Vec4,
    sun: Vec4,
    fog_color: Vec4,
    tide: Vec4,
    ripples: [Vec4; MAX_RIPPLES],
}

impl WaterUniform {
    /// Разница, которой не видно: десятая доля шага цвета экрана, для солнца — две сотых градуса.
    fn close(&self, o: &Self) -> bool {
        let all = |u: &Self| {
            [u.scatter, u.absorb, u.foam, u.waves, u.caustics, u.look, u.sky, u.sun, u.fog_color, u.tide]
        };
        all(self).iter().zip(&all(o)).chain(self.ripples.iter().zip(&o.ripples)).all(|(a, b)| a.abs_diff_eq(*b, 4e-4))
    }
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub struct WaterMaterial {
    #[uniform(0)]
    uniform: WaterUniform,
    #[texture(1)]
    #[sampler(2)]
    reflection: Handle<Image>,
}

impl WaterMaterial {
    /// Вода прудов и речек Янтарного Леса: тот же шейдер, что у моря; настройки ей копирует
    /// `update_material` (с высотой волн пруда). Зеркальная камера стоит на уровне моря,
    /// поэтому её картинка пруду не нужна (отражается небо).
    pub fn pond() -> Self {
        Self { uniform: WaterUniform::default(), reflection: Handle::default() }
    }
}

impl Material for WaterMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/water.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/water.wesl".into()
    }
    /// Вода сама смешивает дно и отражение, поэтому непрозрачная, но читает картинку сцены за собой.
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Opaque
    }
    fn reads_view_transmission_texture(&self) -> bool {
        true
    }
    /// Вода не пишет себя в depth prepass: шейдер читает оттуда глубину дна.
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    /// Вода видна и сверху, и снизу.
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
pub struct ReflectionCamera;

#[derive(Resource)]
pub struct WaterHandle(Handle<WaterMaterial>);

/// Насколько глубоко под водой глаза игрока (0, если над водой).
#[derive(Resource, Default)]
pub struct Underwater {
    pub eye_depth: f32,
}

impl Underwater {
    pub fn active(&self) -> bool {
        self.eye_depth > 0.0
    }
}

/// Полупрозрачная заливка экрана под водой.
#[derive(Component)]
pub struct UnderwaterOverlay;

pub struct WaterPlugin;

impl Plugin for WaterPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<WaterMaterial>::default())
            .init_resource::<WaterSettings>()
            .init_resource::<Underwater>()
            .init_resource::<WaterRipples>()
            .add_systems(Startup, (spawn_water, spawn_overlay))
            .add_systems(Update, follow_reflection)
            .add_systems(Update, rebuild_water)
            .add_systems(
                PostUpdate,
                ((underwater_effects, update_material).chain(), (follow_player, reflect_only_water))
                    .after(TransformSystems::Propagate),
            );
    }
}

/// Маски моря по чанкам (большой мир, шаг 3): зерно мира и чанк → клетки CHUNK×CHUNK.
/// Строятся по требованию (и из фоновых потоков подгрузки), забываются после копания рядом.
#[allow(clippy::type_complexity)]
static SEA: std::sync::RwLock<Option<(u32, HashMap<IVec2, Arc<Vec<bool>>>)>> = std::sync::RwLock::new(None);

/// Насколько окно заливки шире чанка: канал от моря длиннее этого вода не заполнит.
const SEA_MARGIN: i32 = 16;

/// Есть ли в этой клетке настоящая (видимая, связанная с морем) вода. За стеной мира — море.
pub fn is_sea(x: f32, z: f32) -> bool {
    let (x, z) = (x.floor() as i32, z.floor() as i32);
    let half = WORLD_RADIUS * CHUNK;
    if x < -half || z < -half || x >= half || z >= half {
        return true;
    }
    let c = IVec2::new(x.div_euclid(CHUNK), z.div_euclid(CHUNK));
    let mask = sea_mask(c);
    mask[((z - c.y * CHUNK) * CHUNK + (x - c.x * CHUNK)) as usize]
}

/// Маска моря чанка: из запаса или построить.
pub fn sea_mask(c: IVec2) -> Arc<Vec<bool>> {
    // Зерно сохранения, а не рельефа: у мира патча рельеф тоже от мира 1, но клетки другие.
    let seed = terrain::stored_seed();
    if let Ok(g) = SEA.read()
        && let Some((s, map)) = g.as_ref()
        && *s == seed
        && let Some(m) = map.get(&c)
    {
        return m.clone();
    }
    let m = Arc::new(build_sea_mask(c));
    if let Ok(mut g) = SEA.write() {
        let fresh = g.as_ref().is_none_or(|(s, _)| *s != seed);
        if fresh {
            *g = Some((seed, HashMap::new()));
        }
        if let Some((_, map)) = g.as_mut() {
            map.insert(c, m.clone());
        }
    }
    m
}

/// Забыть маски у этих чанков и их соседей (копали: связь с морем могла поменяться).
pub fn forget_sea(chunks: &[IVec2]) {
    if let Ok(mut g) = SEA.write()
        && let Some((_, map)) = g.as_mut()
    {
        for c in chunks {
            for dz in -1..=1 {
                for dx in -1..=1 {
                    map.remove(&(*c + IVec2::new(dx, dz)));
                }
            }
        }
    }
}

/// Клетки моря чанка: под водой и связаны через такие же клетки (в окне чуть шире чанка)
/// с настоящим морем — местом, где и крупный рельеф ниже воды, и дно глубже 0,8 м.
/// Ямка посреди суши ниже уровня воды морем не считается и не даёт «пятна воды».
fn build_sea_mask(c: IVec2) -> Vec<bool> {
    let cells = (CHUNK * CHUNK) as usize;
    // Далеко от центра суша сплошная: моря там не бывает.
    let near = ((c * CHUNK).as_vec2() + CHUNK as f32 / 2.0).abs().max_element() - CHUNK as f32;
    if near > terrain::NO_SEA_BEYOND {
        return vec![false; cells];
    }
    let m = SEA_MARGIN;
    let n = (CHUNK + 2 * m) as usize;
    let (ox, oz) = (c.x * CHUNK - m, c.y * CHUNK - m);
    let size = n + 1;
    let mut heights = Vec::with_capacity(size * size);
    for z in 0..size as i32 {
        for x in 0..size as i32 {
            heights.push(terrain::node_height(ox + x, oz + z));
        }
    }
    let min_h: Vec<f32> = (0..n * n)
        .map(|i| {
            let (x, z) = (i % n, i / n);
            let i00 = z * size + x;
            heights[i00].min(heights[i00 + 1]).min(heights[i00 + size]).min(heights[i00 + size + 1])
        })
        .collect();
    if min_h.iter().all(|h| *h >= WATER_Y) {
        return vec![false; cells];
    }
    let mut sea = vec![false; n * n];
    let mut stack = Vec::new();
    for (i, h) in min_h.iter().enumerate() {
        if *h >= WATER_Y - 0.8 {
            continue;
        }
        let (x, z) = (ox + (i % n) as i32, oz + (i / n) as i32);
        if terrain::natural_height(x, z) < WATER_Y - 0.8 && terrain::coarse_height(x, z) < WATER_Y + 0.5 {
            sea[i] = true;
            stack.push(i);
        }
    }
    while let Some(i) = stack.pop() {
        let (x, z) = (i % n, i / n);
        let mut go = |j: usize| {
            if !sea[j] && min_h[j] < WATER_Y {
                sea[j] = true;
                stack.push(j);
            }
        };
        if x > 0 {
            go(i - 1);
        }
        if x + 1 < n {
            go(i + 1);
        }
        if z > 0 {
            go(i - n);
        }
        if z + 1 < n {
            go(i + n);
        }
    }
    let mut out = Vec::with_capacity(cells);
    for z in 0..CHUNK as usize {
        for x in 0..CHUNK as usize {
            out.push(sea[(z + m as usize) * n + x + m as usize]);
        }
    }
    out
}

/// Есть ли здесь море без учёта копания (дно глубже 0,8 м там, где и крупный рельеф ниже воды).
/// Дёшево, без масок: для поиска мест на весь мир (обломки).
pub fn natural_sea(x: f32, z: f32) -> bool {
    let (x, z) = (x.floor() as i32, z.floor() as i32);
    terrain::natural_height(x, z) < WATER_Y - 0.8 && terrain::coarse_height(x, z) < WATER_Y + 0.5
}

/// Насколько точка под водой (м); если в этой клетке воды нет (яма посреди суши) — сильно меньше нуля.
pub fn depth_at(p: Vec3) -> f32 {
    // Подводные туннели залиты целиком (кроме самого камня: туда залетает только наблюдатель).
    if crate::seacave::inside(p) {
        return if crate::seacave::deep_in_rock(p) { -100.0 } else { level_at(p) - p.y };
    }
    // Глубоко под дном (в земле) воды нет: наблюдатель там летит без эффекта воды.
    if p.y < terrain::surface_y(p.x, p.z) - 0.6 {
        return -100.0;
    }
    // В шахте воды нет, даже если сверху море.
    if p.y > crate::camp::mine::MINE_TOP && is_sea(p.x, p.z) { WATER_Y - p.y } else { -100.0 }
}

/// Уровень любой открытой воды над точкой: море или речка и пруд Янтарного леса.
/// Для всплесков, кругов и звуков (плавание и «под водой» — только море, `depth_at`).
pub fn surface_level(x: f32, z: f32) -> Option<f32> {
    if is_sea(x, z) { Some(WATER_Y) } else { crate::world::brooks::level_at(x, z) }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// На сколько видимая вода сейчас выше `WATER_Y`: волны, «дыхание» и накат — то же, что
/// `vertex` в water.wesl (менять вместе). `depth` — глубина дна под точкой.
fn surface_lift(s: &WaterSettings, p: Vec2, depth: f32, t: f32) -> f32 {
    let dirs = [Vec2::new(0.96, 0.28), Vec2::new(-0.55, 0.83), Vec2::new(0.20, -0.98)];
    let (freq, amp, speed) = ([0.22, 0.38, 0.7], [0.60, 0.30, 0.15], [0.9, 1.2, 1.6]);
    let waves: f32 = (0..3).map(|i| (p.dot(dirs[i]) * freq[i] + t * speed[i] * s.wave_speed).sin() * amp[i]).sum();
    let tau = std::f32::consts::TAU;
    let breathe = s.tide_height * (t * tau / s.tide_period).sin();
    let shore = 1.0 - smoothstep(0.0, 2.5, depth);
    let along = (p.x * 0.07 + p.y * 0.05).sin() * 1.5;
    let swash = s.swash_height * shore * (0.5 + 0.5 * (t * tau / s.swash_period - depth * 3.0 + along).sin());
    waves * s.wave_height * smoothstep(0.0, 1.5, depth) + (breathe + swash).max(-0.6 * depth)
}

/// Накат в пруду и речке: то же, что `pond_lift` в water.wesl (менять вместе).
pub fn pond_lift(s: &WaterSettings, p: Vec2, t: f32) -> f32 {
    let a = t * std::f32::consts::TAU / s.swash_period + p.x * 0.10 + p.y * 0.07;
    0.085 * a.sin() + 0.03 * (a * 2.0 + 0.9).sin()
}

/// Уровень спокойной воды над точкой: море или воздушный карман в подводных туннелях.
pub fn level_at(p: Vec3) -> f32 {
    crate::seacave::pocket_level(p).unwrap_or(WATER_Y)
}

/// Высота видимой воды над точкой сейчас.
pub fn surface_at(s: &WaterSettings, p: Vec3, t: f32) -> f32 {
    // В кармане вода стоячая, чуть колышется.
    // В кармане вода стоячая: тело просто держится на месте, не качаясь.
    if let Some(l) = crate::seacave::pocket_level(p) {
        let _ = t;
        return l;
    }
    let depth = (WATER_Y - terrain::surface_y(p.x, p.z)).max(0.0);
    WATER_Y + surface_lift(s, p.xz(), depth, t)
}

/// Пересчитать маски моря по нынешнему рельефу (новый мир, загрузка).
pub fn refresh_sea() {
    if let Ok(mut g) = SEA.write() {
        *g = None;
    }
}

/// Сетка воды чанка (в мировых координатах). `None`, если воды в чанке нет.
/// Клетка с водой: хоть один угол под водой или чуть выше (туда вода забегает при накате),
/// и рядом (до 2 клеток) есть море.
pub fn water_chunk_mesh(c: IVec2) -> Option<Mesh> {
    let size = (CHUNK + 1) as usize;
    let (ox, oz) = (c.x * CHUNK, c.y * CHUNK);
    let mut heights = Vec::with_capacity(size * size);
    for z in 0..=CHUNK {
        for x in 0..=CHUNK {
            heights.push(terrain::node_height(ox + x, oz + z));
        }
    }
    let cells = CHUNK as usize;
    let mut indices: Vec<u32> = Vec::new();
    for z in 0..cells {
        for x in 0..cells {
            let i00 = z * size + x;
            let min_h = heights[i00].min(heights[i00 + 1]).min(heights[i00 + size]).min(heights[i00 + size + 1]);
            if min_h >= WATER_Y + SHORE_REACH {
                continue;
            }
            let (wx, wz) = (ox + x as i32, oz + z as i32);
            let near_sea = (-2..=2).any(|dz| (-2..=2).any(|dx| is_sea((wx + dx) as f32, (wz + dz) as f32)));
            if near_sea {
                let q = [i00, i00 + size + 1, i00 + 1, i00, i00 + size, i00 + size + 1].map(|i| i as u32);
                indices.extend_from_slice(&q);
            }
        }
    }
    if indices.is_empty() {
        return None;
    }
    let mut positions = Vec::with_capacity(size * size);
    let mut colors = Vec::with_capacity(size * size);
    for z in 0..=CHUNK {
        for x in 0..=CHUNK {
            let h = heights[(z as usize) * size + x as usize];
            positions.push([(ox + x) as f32, WATER_Y, (oz + z) as f32]);
            // Глубина в красном канале, шейдер читает её как есть.
            colors.push([(WATER_Y - h).max(0.0), 0.0, 0.0, 1.0]);
        }
    }
    let normals = vec![[0.0, 1.0, 0.0]; positions.len()];
    // Готовая рамка: материал воды меняется каждый кадр (см. nature::models::with_final_aabb).
    Some(crate::nature::models::with_final_aabb(
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
            .with_inserted_indices(Indices::U32(indices)),
    ))
}

/// Ставит воду чанка (её ставит и убирает подгрузка мира вместе с чанком).
pub fn spawn_water_chunk(commands: &mut Commands, meshes: &mut Assets<Mesh>, mat: &WaterHandle, c: IVec2, mesh: Mesh) -> Entity {
    // Рамка своя: материал воды меняется каждый кадр, и Bevy каждый раз заново обмерял бы все куски
    // по вершинам (1,5 мс на кадр, замер 2026-12-19). Меш заменили — рамку меняет `rebuild_water`.
    let frame = bevy::camera::primitives::MeshAabb::get_aabb(&mesh).unwrap_or_default();
    commands
        .spawn((
            WaterChunk(c),
            (frame, bevy::camera::visibility::NoAutoAabb),
            crate::world::ChunkOf(c),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(mat.0.clone()),
            Transform::default(),
            RenderLayers::layer(WATER_LAYER),
            bevy::light::NotShadowCaster,
        ))
        .id()
}

fn spawn_water(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<WaterMaterial>>,
) {
    // Половинное разрешение: дешевле и отражение мягче, как сквозь рябь.
    let start = crate::pixel::size() / 2;
    let mut image = Image::new_target_texture(
        start.x,
        start.y,
        TextureFormat::Bgra8UnormSrgb,
        None,
    );
    image.sampler = ImageSampler::linear();
    let reflection = images.add(image);
    commands.insert_resource(crate::pixel::ReflectionTarget(reflection.clone()));

    // Камера отражений рисуется раньше камеры игрока и не видит саму воду.
    commands.spawn((
        ReflectionCamera,
        Camera3d::default(),
        Camera {
            order: -2,
            ..default()
        },
        bevy::camera::RenderTarget::Image(reflection.clone().into()),
        Projection::Perspective(PerspectiveProjection {
            fov: crate::player::FOV_DEGREES.to_radians(),
            far: 1200.0,
            ..default()
        }),
        Msaa::Off,
        Tonemapping::None,
        // Без тонмаппинга дизеринг не работает, Bevy предупреждает в логе.
        bevy::core_pipeline::tonemapping::DebandDither::Disabled,
        DistanceFog {
            falloff: FogFalloff::Linear {
                start: FOG_START,
                end: FOG_END,
            },
            ..default()
        },
        RenderLayers::from_layers(&[0, BODY_LAYER]),
        Transform::default(),
    ));

    let material = materials.add(WaterMaterial {
        uniform: WaterUniform::default(),
        reflection,
    });
    // Сами сетки воды ставит подгрузка мира по чанкам (`spawn_water_chunk`).
    commands.insert_resource(WaterHandle(material));
}

/// Вода одного чанка: глубина записана в вершинах, после копания её надо пересобрать.
#[derive(Component)]
pub struct WaterChunk(pub IVec2);

/// После копания пересобирает воду в этих чанках и рядом (у сетки воды запас в 2 клетки).
fn rebuild_water(
    mut commands: Commands,
    mut changed: MessageReader<crate::world::GroundChanged>,
    stream: Res<crate::world::stream::Stream>,
    handle: Option<Res<WaterHandle>>,
    chunks: Query<(Entity, &WaterChunk, &Mesh3d)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let mut want: Vec<IVec2> = Vec::new();
    for ev in changed.read() {
        forget_sea(&ev.0);
        for c in &ev.0 {
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let n = *c + IVec2::new(dx, dz);
                    if !want.contains(&n) && stream.loaded(n) {
                        want.push(n);
                    }
                }
            }
        }
    }
    let Some(handle) = handle else {
        return;
    };
    if want.is_empty() {
        return;
    }
    for c in want {
        let mesh = water_chunk_mesh(c);
        let old = chunks.iter().find(|(_, w, _)| w.0 == c);
        match (old, mesh) {
            (Some((e, _, m)), Some(mesh)) => {
                commands.entity(e).insert(bevy::camera::primitives::MeshAabb::get_aabb(&mesh).unwrap_or_default());
                if let Some(mut slot) = meshes.get_mut(&m.0) {
                    *slot = mesh;
                }
            }
            (Some((e, _, _)), None) => commands.entity(e).despawn(),
            (None, Some(mesh)) => {
                spawn_water_chunk(&mut commands, &mut meshes, &handle, c, mesh);
            }
            (None, None) => {}
        }
    }
}

/// Картинка отражений пересоздаётся при смене размера окна: материал воды переключаем на новую.
fn follow_reflection(
    target: Option<Res<crate::pixel::ReflectionTarget>>,
    handle: Option<Res<WaterHandle>>,
    mut materials: ResMut<Assets<WaterMaterial>>,
) {
    let (Some(target), Some(handle)) = (target, handle) else {
        return;
    };
    if !target.is_changed() {
        return;
    }
    if let Some(mut m) = materials.get_mut(&handle.0)
        && m.reflection != target.0
    {
        m.reflection = target.0.clone();
    }
}

fn spawn_overlay(mut commands: Commands) {
    commands.spawn((
        UnderwaterOverlay,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        BackgroundColor(Color::srgba(0.05, 0.45, 0.6, 0.22)),
        Visibility::Hidden,
    ));
}

/// Под водой: густой сине-зелёный туман, темнее с глубиной, и заливка экрана.
/// Работает после неба (Update), поэтому перекрывает его цвет тумана.
fn underwater_effects(
    time: Res<Time>,
    settings: Res<WaterSettings>,
    state: Res<SkyState>,
    mut underwater: ResMut<Underwater>,
    mut camera: Query<(&GlobalTransform, &mut DistanceFog), With<PlayerCamera>>,
    mut overlay: Query<(&mut Visibility, &mut BackgroundColor), With<UnderwaterOverlay>>,
) {
    let Ok((cam, mut fog)) = camera.single_mut() else {
        return;
    };
    // По видимой воде: она качается на полметра, и раньше под волной эффекта не было.
    let eye = cam.translation();
    let lift = surface_at(&settings, eye, time.elapsed_secs_wrapped()) - level_at(eye);
    underwater.eye_depth = (depth_at(eye) + lift).max(0.0);
    let active = underwater.active();
    let k = (underwater.eye_depth / 14.0).clamp(0.0, 1.0);
    let light = 0.14 + 0.86 * state.day;

    if active {
        let c = mix3([0.05, 0.50, 0.58], [0.0, 0.06, 0.16], k).map(|v| v * light);
        fog.color = srgb(c);
        fog.falloff = FogFalloff::Linear {
            start: 0.0,
            end: 34.0 - 16.0 * k,
        };
    } else {
        fog.falloff = FogFalloff::Linear {
            start: FOG_START,
            end: FOG_END,
        };
    }

    if let Ok((mut vis, mut bg)) = overlay.single_mut() {
        *vis = if active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        bg.0 = Color::srgba(0.02 * light, 0.40 * light, 0.55 * light, 0.20 + 0.35 * k);
    }
}

fn lin(c: [f32; 3]) -> Vec4 {
    srgb(c).to_linear().to_vec4()
}

/// Каждый кадр переносит настройки, время суток, туман камеры и круги в материал воды (и прудов).
#[allow(clippy::too_many_arguments)]
fn update_material(
    time: Res<Time>,
    settings: Res<WaterSettings>,
    state: Res<SkyState>,
    handle: Res<WaterHandle>,
    pond: Option<Res<crate::world::brooks::BrookMat>>,
    mut ripples: ResMut<WaterRipples>,
    camera: Query<&DistanceFog, With<PlayerCamera>>,
    mut materials: ResMut<Assets<WaterMaterial>>,
    hidden: Res<crate::world::cull::Underground>,
) {
    for r in &mut ripples.list {
        r.1 += time.delta_secs();
    }
    ripples.list.retain(|r| r.1 < 1.6);

    // Под землёй воды поверхности не видно. Материал не трогаем: его смена заставляет Bevy обойти все куски.
    if hidden.0 {
        return;
    }
    let Some(now) = materials.get(&handle.0) else {
        return;
    };
    let reflection = now.reflection.clone();
    let s = &*settings;
    let (mut fog_color, mut fog_start, mut fog_end) = (lin(state.horizon), FOG_START, FOG_END);
    if let Ok(fog) = camera.single() {
        fog_color = fog.color.to_linear().to_vec4();
        if let FogFalloff::Linear { start, end } = fog.falloff {
            (fog_start, fog_end) = (start, end);
        }
    }
    let (light_dir, intensity) = if state.sun_height > -0.05 {
        (state.sun_dir, 0.3 + 0.7 * state.day)
    } else {
        (state.moon_dir, 0.25 * state.stars)
    };
    let intensity = intensity * state.light().1 * (1.0 - 0.6 * state.overcast);
    let mut list = [Vec4::ZERO; MAX_RIPPLES];
    for (slot, (at, age, strength)) in list.iter_mut().zip(&ripples.list) {
        *slot = Vec4::new(at.x, at.y, *age, *strength);
    }

    let fresh = WaterUniform {
        scatter: lin(s.scatter_color).with_w(s.scatter_per_meter),
        absorb: Vec4::new(
            s.absorb_rgb[0],
            s.absorb_rgb[1],
            s.absorb_rgb[2],
            s.absorb_strength,
        ),
        foam: lin(s.foam_color).with_w(s.foam_width),
        waves: Vec4::new(s.wave_height, s.wave_speed, s.ripple_strength, s.refraction),
        caustics: Vec4::new(
            s.caustics_size,
            s.caustics_speed,
            s.caustics_brightness,
            s.caustics_depth,
        ),
        look: Vec4::new(s.reflection_strength, s.sun_glint, s.foam_speed, 0.0),
        sky: Vec4::new(state.day, fog_start, fog_end, 0.0),
        sun: light_dir.extend(intensity),
        fog_color,
        tide: Vec4::new(
            s.tide_height,
            std::f32::consts::TAU / s.tide_period,
            s.swash_height,
            std::f32::consts::TAU / s.swash_period,
        ),
        ripples: list,
    };
    // Солнце и туман ползут каждый кадр на доли, которых не видно: материал ждёт заметной разницы.
    let pond_stale = pond.as_ref().and_then(|p| materials.get(&p.0)).is_some_and(|p| p.reflection != reflection);
    if now.uniform.close(&fresh) && !pond_stale {
        return;
    }
    let mut pond_uniform = fresh.clone();
    if let Some(mut m) = materials.get_mut(&handle.0) {
        m.uniform = fresh;
    }
    // Без настоящей картинки в привязке материал не рисуется; пруд её не читает.
    pond_uniform.look.w = s.pond_wave_height.max(0.001);
    pond_uniform.scatter = lin(s.pond_scatter_color).with_w(s.pond_scatter_per_meter);
    pond_uniform.absorb = Vec4::new(s.pond_absorb_rgb[0], s.pond_absorb_rgb[1], s.pond_absorb_rgb[2], s.pond_absorb_strength);
    if let Some(mut pm) = pond.and_then(|p| materials.get_mut(&p.0)) {
        pm.uniform = pond_uniform;
        pm.reflection = reflection;
    }
}

/// Воды в кадре нет — отражать нечего: второй проход по миру выключается.
fn reflect_only_water(seen: Query<&ViewVisibility, With<MeshMaterial3d<WaterMaterial>>>, mut cam: Query<&mut Camera, With<ReflectionCamera>>, mut left: Local<u32>) {
    let Ok(mut cam) = cam.single_mut() else { return };
    // С запасом в несколько кадров: вода у края кадра не мигает.
    *left = if seen.iter().any(|v| v.get()) { 10 } else { left.saturating_sub(1) };
    let on = *left > 0;
    if cam.is_active != on {
        cam.is_active = on;
    }
}

/// Камера отражений стоит зеркально камере игрока относительно поверхности воды.
fn follow_player(
    player: Query<&GlobalTransform, (With<PlayerCamera>, Without<ReflectionCamera>)>,
    mut reflection: Query<(&mut Transform, &mut GlobalTransform), With<ReflectionCamera>>,
) {
    let (Ok(cam), Ok((mut tf, mut gtf))) = (player.single(), reflection.single_mut()) else {
        return;
    };
    let pos = cam.translation();
    let fwd = cam.forward();
    let mirrored_pos = Vec3::new(pos.x, 2.0 * WATER_Y - pos.y, pos.z);
    let mirrored_fwd = Vec3::new(fwd.x, -fwd.y, fwd.z);
    *tf = Transform::from_translation(mirrored_pos).looking_to(mirrored_fwd, Vec3::Y);
    *gtf = GlobalTransform::from(*tf);
}

#[cfg(test)]
mod sea_tests {
    use super::*;

    #[test]
    fn visible_water_moves_but_stays_near_its_level() {
        let s = WaterSettings::default();
        let lift = |t: f32| surface_lift(&s, Vec2::new(10.0, -30.0), 6.0, t);
        let all: Vec<f32> = (0..600).map(|i| lift(i as f32 * 0.1)).collect();
        assert!(all.iter().all(|l| l.abs() < 0.7));
        assert!(all.iter().any(|l| *l > 0.15) && all.iter().any(|l| *l < -0.15));
    }

    #[test]
    fn sea_mask_follows_terrain() {
        let _seed = terrain::lock_seed(0);
        // Глубокое море у острова — море, суша — нет, у Дюн моря нет совсем.
        let (mut deep, mut dry) = (0, 0);
        for z in (-250..250).step_by(10) {
            for x in (-250..250).step_by(10) {
                let h = terrain::node_height(x, z).max(terrain::node_height(x + 1, z + 1)).max(terrain::node_height(x + 1, z)).max(terrain::node_height(x, z + 1));
                if h < WATER_Y - 2.0 && terrain::coarse_height(x, z) < WATER_Y {
                    assert!(is_sea(x as f32 + 0.5, z as f32 + 0.5), "{x} {z}");
                    deep += 1;
                }
                if terrain::node_height(x, z).min(terrain::node_height(x + 1, z + 1)) > WATER_Y + 0.5 {
                    assert!(!is_sea(x as f32 + 0.5, z as f32 + 0.5), "{x} {z}");
                    dry += 1;
                }
            }
        }
        assert!(deep > 20 && dry > 20, "{deep} {dry}");
        assert!(sea_mask(IVec2::new(60, -10)).iter().all(|s| !s));
        assert!(water_chunk_mesh(IVec2::new(60, -10)).is_none());
    }
}
