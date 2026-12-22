//! Мир поверхности: гладкий рельеф кусками-чанками и вода.
//! Подземелья и копание появятся на этапах 3-4 отдельной системой.

pub mod brooks;
pub mod cull;
pub mod edge;
pub mod seabed;
pub mod stream;
pub mod terrain;

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// Сторона чанка в метрах (и в клетках сетки).
pub const CHUNK: i32 = 32;
/// Мир занимает чанки от -WORLD_RADIUS до WORLD_RADIUS - 1 по каждой оси.
pub const WORLD_RADIUS: i32 = 52;
pub const SEA_LEVEL: i32 = 14;
/// Сколько метров покрывает одна плитка текстуры травы.
const TEXTURE_METERS: f32 = 2.0;

/// Выбирает зерно мира и ставит его. `DREAMORE_SEED` задаёт зерно явно,
/// в режиме снимков по умолчанию 0 (эталонная карта), иначе каждый запуск — новый мир.
/// Случайное зерно перебирается, пока точка появления не окажется на суше.
pub fn pick_seed() -> u32 {
    let fixed = std::env::var("DREAMORE_SEED")
        .ok()
        .and_then(|s| s.trim().parse().ok());
    let shot = std::env::var_os("DREAMORE_SHOT").is_some();
    let seed = match fixed {
        Some(s) => s,
        None if shot => 0,
        None => random_seed(water_range()),
    };
    terrain::set_world_seed(seed);
    seed
}

/// Случайное зерно: точка появления на суше и доля моря в `range`. Ставит его в terrain.
pub fn random_seed(range: std::ops::Range<f32>) -> u32 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    let mut s = ((nanos ^ (nanos >> 29)).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) as u32;
    for _ in 0..600 {
        terrain::set_world_seed(s);
        // Суша под ногами и нужная доля моря (настройка «Вода» при создании мира).
        let share = terrain::water_share();
        if terrain::node_height(0, 0) > SEA_LEVEL as f32 + 3.0 && range.contains(&share) {
            break;
        }
        s = s.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    }
    terrain::set_world_seed(s);
    s
}

/// Доля моря на карте по настройке DREAMORE_WATER: low — больше суши, high — океаны и острова.
fn water_range() -> std::ops::Range<f32> {
    match std::env::var("DREAMORE_WATER").as_deref() {
        Ok("low") => water_option(0),
        Ok("high") => water_option(2),
        _ => water_option(1),
    }
}

/// Доля моря для настройки «Вода»: 0 мало, 1 норма, 2 много.
pub fn water_option(k: u8) -> std::ops::Range<f32> {
    match k {
        0 => 0.2..0.38,
        2 => 0.62..0.8,
        _ => 0.38..0.62,
    }
}

/// Зерно из того, что ввёл игрок: число как есть, слово — через хеш (как в Minecraft).
pub fn seed_from_text(text: &str) -> Option<u32> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if let Ok(n) = t.parse::<u32>() {
        return Some(n);
    }
    let mut h: u32 = 0x811C_9DC5;
    for b in t.bytes() {
        h = (h ^ b as u32).wrapping_mul(0x0100_0193);
    }
    Some(h)
}

/// Половина ширины мира: здесь стоит стена, дальше игрок не уходит.
pub const fn world_half_size() -> f32 {
    (WORLD_RADIUS * CHUNK) as f32
}

/// Чанк рельефа.
#[derive(Component)]
pub struct TerrainChunk(pub IVec2);

/// Всё, что подгружено вместе с чанком (рельеф, трава, природа): выгружается вместе с ним.
#[derive(Component, Clone, Copy, Debug)]
pub struct ChunkOf(pub IVec2);

/// Материал рельефа: 0 — обычный (кромки, комья, пещеры берут его вид), 1 — чанки рельефа,
/// тот же вид плюс каустики на морском дне (`seabed`).
#[derive(Resource)]
pub struct TerrainMat(pub Handle<StandardMaterial>, pub Handle<seabed::TerrainMaterial>);

/// Рельеф в этих чанках изменился (копание): пересобрать сетку, траву, воду.
#[derive(Message, Clone)]
pub struct GroundChanged(pub Vec<IVec2>);

/// Чанк, в котором лежит узел сетки, и соседние, если узел на их границе
/// (у края чанка нормали считаются по соседям, поэтому захватываем ещё узел).
pub fn chunks_of_node(x: i32, z: i32, out: &mut Vec<IVec2>) {
    for dz in -1..=1 {
        for dx in -1..=1 {
            let c = IVec2::new((x + dx).div_euclid(CHUNK), (z + dz).div_euclid(CHUNK));
            if !out.contains(&c) {
                out.push(c);
            }
        }
    }
}

pub struct WorldPlugin;

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((edge::EdgePlugin, seabed::SeabedPlugin))
            .add_message::<GroundChanged>()
            .init_resource::<stream::Stream>()
            .add_systems(Startup, (brooks::setup_material, build_world))
            .add_systems(Update, (stream::unload_chunks, stream::stream_chunks, rebuild_chunks).chain())
            .add_systems(Update, biome_music)
            .init_resource::<cull::Underground>()
            .add_systems(PostUpdate, cull::cull_surface.before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate));
    }
}

/// Музыка по биому под ногами: в Дюнах — тревожная.
fn biome_music(player: Query<&Transform, With<crate::player::Player>>, mut cur: ResMut<crate::music::CurrentBiome>) {
    let Ok(tf) = player.single() else {
        return;
    };
    let want = match terrain::biome_at(tf.translation.x, tf.translation.z) {
        terrain::Biome::Dunes => crate::music::Biome::Danger,
        terrain::Biome::Dream => crate::music::Biome::Dreamcore,
        terrain::Biome::Amber => crate::music::Biome::Calm,
    };
    // В подводных туннелях — свой трек.
    let want = if crate::seacave::under_bed(tf.translation + Vec3::Y) > 0.5 { crate::music::Biome::SeaCave } else { want };
    // В шахте — пещерная музыка, в серной зоне — свой трек (раньше под землёй играл трек поверхности).
    let p = tf.translation;
    let want = if p.y < crate::camp::mine::MINE_TOP {
        if crate::camp::mine::in_sulfur(p) { crate::music::Biome::Sulfur } else { crate::music::Biome::Cave }
    } else {
        want
    };
    if cur.0 != want {
        cur.0 = want;
    }
}

fn hash(x: u32, y: u32) -> f32 {
    let mut h = x
        .wrapping_mul(374_761_393)
        .wrapping_add(y.wrapping_mul(668_265_263));
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0xffff) as f32 / 65535.0
}

/// Светлая шумовая текстура 16x16: цвет даёт вершина, текстура добавляет пиксельную фактуру.
pub(crate) fn detail_texture() -> Image {
    let size = 16u32;
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let n = hash(x, y);
            let blade = if hash(x * 7 + 3, y / 2) > 0.86 {
                0.05
            } else {
                0.0
            };
            let v = 0.92 + n * 0.08 - blade;
            let b = (v.clamp(0.0, 1.0) * 255.0) as u8;
            data.extend_from_slice(&[b, b, b, 255]);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::nearest()
    });
    image
}

fn node_normal(x: i32, z: i32) -> Vec3 {
    let dx = terrain::node_height(x - 1, z) - terrain::node_height(x + 1, z);
    let dz = terrain::node_height(x, z - 1) - terrain::node_height(x, z + 1);
    Vec3::new(dx, 2.0, dz).normalize()
}

fn build_chunk_mesh(chunk: IVec2) -> Mesh {
    let n = (CHUNK + 1) as usize;
    let mut positions = Vec::with_capacity(n * n);
    let mut normals = Vec::with_capacity(n * n);
    let mut uvs = Vec::with_capacity(n * n);
    let mut colors = Vec::with_capacity(n * n);
    // Над узлом море (1) или нет (0): по нему шейдер рельефа рисует каустики только на дне.
    let mut sea = Vec::with_capacity(n * n);

    let ox = chunk.x * CHUNK;
    let oz = chunk.y * CHUNK;
    for lz in 0..=CHUNK {
        for lx in 0..=CHUNK {
            let (wx, wz) = (ox + lx, oz + lz);
            let h = terrain::node_height(wx, wz);
            let normal = node_normal(wx, wz);
            let c = terrain::node_color(wx, wz, h, normal.y);
            let c = terrain::dug_color(wx, wz, c);
            positions.push([lx as f32, h, lz as f32]);
            normals.push(normal.to_array());
            uvs.push([wx as f32 / TEXTURE_METERS, wz as f32 / TEXTURE_METERS]);
            colors.push(Color::srgb(c[0], c[1], c[2]).to_linear().to_f32_array());
            let wet = h < crate::water::WATER_Y && crate::water::is_sea(wx as f32 + 0.5, wz as f32 + 0.5);
            sea.push([if wet { 1.0f32 } else { 0.0 }, 0.0]);
        }
    }

    let mut indices = Vec::with_capacity((CHUNK * CHUNK * 6) as usize);
    for lz in 0..CHUNK as u32 {
        for lx in 0..CHUNK as u32 {
            let i00 = lz * n as u32 + lx;
            let i10 = i00 + 1;
            let i01 = i00 + n as u32;
            let i11 = i01 + 1;
            // Ствол шахты лагеря: в земле дыра, в неё уходит лифт.
            let wx = chunk.x * CHUNK + lx as i32;
            let wz = chunk.y * CHUNK + lz as i32;
            if crate::camp::layout::shaft_cell(wx, wz) || crate::seacave::hole_cell(wx, wz) || crate::structures::sites::hole_cell(wx, wz) || crate::camp::mine::open_cell(wx, wz) {
                continue;
            }
            // Диагональ (0,0)-(1,1), как в terrain::surface_y.
            indices.extend_from_slice(&[i00, i11, i10, i00, i01, i11]);
        }
    }

    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, sea)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}

/// Материал рельефа. Сами чанки ставит подгрузка (`stream`).
fn build_world(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut seabed: ResMut<Assets<seabed::TerrainMaterial>>,
) {
    let base = StandardMaterial {
        base_color_texture: Some(images.add(detail_texture())),
        perceptual_roughness: 1.0,
        reflectance: 0.0,
        ..default()
    };
    let chunks = seabed.add(seabed::TerrainMaterial { base: base.clone(), extension: seabed::Seabed { u: seabed::uniform(16.0, 0.0) } });
    commands.insert_resource(TerrainMat(materials.add(base), chunks));
}

/// Пересобирает сетки чанков, где копали.
fn rebuild_chunks(
    mut changed: MessageReader<GroundChanged>,
    chunks: Query<(&TerrainChunk, &Mesh3d)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let mut want: Vec<IVec2> = Vec::new();
    for ev in changed.read() {
        for c in &ev.0 {
            if !want.contains(c) {
                want.push(*c);
            }
        }
    }
    if want.is_empty() {
        return;
    }
    for (chunk, mesh) in &chunks {
        if want.contains(&chunk.0)
            && let Some(mut m) = meshes.get_mut(&mesh.0)
        {
            *m = build_chunk_mesh(chunk.0);
        }
    }
}
