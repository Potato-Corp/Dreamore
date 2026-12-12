//! Камни как у главного референса (docs/refs, картинки пользователя 4–7): куча угловатых
//! глыб разного размера под случайными углами. У каждой глыбы неровные грани, каждая грань —
//! пиксельная пятнистая текстура со светлой обводкой по рёбрам. Камень ломается кусками:
//! маска `mask` — какие глыбы ещё на месте, меш пересобирается по ней.

use super::models::{Rng, RockColor};
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// Больше стольких глыб в камне не бывает (маска — u32).
pub const MAX_CHUNKS: usize = 24;
/// Сколько вариантов текстуры грани в атласе (по горизонтали).
const TEX_VARIANTS: u32 = 6;
const TEX: u32 = 16;

/// Одна глыба: центр, полуразмеры, поворот и 8 сдвинутых углов (в своих осях).
#[derive(Clone, Debug)]
pub struct Chunk {
    pub center: Vec3,
    pub half: Vec3,
    pub rot: Quat,
    corners: [Vec3; 8],
    /// Светлота каждой из 6 граней и номер текстуры.
    faces: [(f32, u32); 6],
    /// Вкрапления минерала (рудоносная глыба шахты): цвет пятен на гранях.
    pub tint: Option<[f32; 3]>,
}

#[derive(Clone, Debug)]
pub struct ChunkRock {
    pub chunks: Vec<Chunk>,
    pub color: RockColor,
}

impl ChunkRock {
    pub fn full_mask(&self) -> u32 {
        if self.chunks.len() >= 32 {
            u32::MAX
        } else {
            (1u32 << self.chunks.len()) - 1
        }
    }
}

/// Камень из глыб. `big` — большая скала (много глыб), иначе камень поменьше.
pub fn chunk_rock(rng: &mut Rng, color: RockColor, big: bool) -> ChunkRock {
    let (rx, ry, n) = if big {
        (
            rng.range(1.8, 2.5),
            rng.range(2.2, 3.0),
            18 + (rng.next() * 7.0) as usize,
        )
    } else {
        (
            rng.range(0.9, 1.3),
            rng.range(0.9, 1.4),
            8 + (rng.next() * 5.0) as usize,
        )
    };
    let rz = rx * rng.range(0.75, 1.1);
    let mut chunks = Vec::with_capacity(n);
    for i in 0..n.min(MAX_CHUNKS) {
        // Первая глыба — крупное ядро в середине, остальные вокруг и сверху.
        let (pos, s) = if i == 0 {
            (
                Vec3::new(0.0, ry * 0.35, 0.0),
                rx.min(ry) * rng.range(0.5, 0.62),
            )
        } else {
            let a = rng.range(0.0, std::f32::consts::TAU);
            let d = rng.next().sqrt() * 0.85;
            let (x, z) = (a.cos() * d * rx, a.sin() * d * rz);
            // Высота купола в этой точке: глыбы лежат кучей, наверху меньше.
            let dome = ry * (1.0 - d * d).max(0.05).sqrt();
            let y = dome * rng.range(0.3, 0.95);
            let s = rx.min(ry) * rng.range(0.24, 0.42) * (1.1 - d * 0.3);
            (Vec3::new(x, y, z), s)
        };
        chunks.push(boulder(rng, pos, s));
    }
    settle(&mut chunks);
    ChunkRock { chunks, color }
}

/// Одна угловатая глыба с центром `pos` и полуразмером около `s`.
pub fn boulder(rng: &mut Rng, pos: Vec3, s: f32) -> Chunk {
    let half = Vec3::new(
        s * rng.range(0.75, 1.25),
        s * rng.range(0.7, 1.2),
        s * rng.range(0.75, 1.25),
    );
    boulder_half(rng, pos, half)
}

/// Глыба с заданными полуразмерами.
pub fn boulder_half(rng: &mut Rng, pos: Vec3, half: Vec3) -> Chunk {
    let rot = Quat::from_rotation_y(rng.range(0.0, std::f32::consts::TAU))
        * Quat::from_rotation_x(rng.range(-0.55, 0.55))
        * Quat::from_rotation_z(rng.range(-0.55, 0.55));
    // Углы коробки сдвинуты случайно: грани неровные, углы «рваные».
    let corners = std::array::from_fn(|k| {
        let sign = Vec3::new(
            if k & 1 == 0 { -1.0 } else { 1.0 },
            if k & 2 == 0 { -1.0 } else { 1.0 },
            if k & 4 == 0 { -1.0 } else { 1.0 },
        );
        let jit = Vec3::new(
            rng.range(-0.3, 0.2),
            rng.range(-0.3, 0.2),
            rng.range(-0.3, 0.2),
        );
        // Часть углов сильно вдавлена к центру: вместо коробки — глыба со сколами.
        let chip = if rng.next() < 0.35 {
            rng.range(0.6, 0.8)
        } else {
            1.0
        };
        sign * half * (Vec3::ONE + jit) * chip
    });
    let faces = std::array::from_fn(|_| {
        (
            rng.range(0.72, 1.15),
            (rng.next() * TEX_VARIANTS as f32) as u32 % TEX_VARIANTS,
        )
    });
    Chunk {
        center: pos,
        half,
        rot,
        corners,
        faces,
        tint: None,
    }
}

impl Chunk {
    /// Границы глыбы по осям (в осях камня).
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for c in &self.corners {
            let p = self.center + self.rot * *c;
            lo = lo.min(p);
            hi = hi.max(p);
        }
        (lo, hi)
    }
}

/// Перекрываются ли глыбы сверху вниз (по XZ, с запасом внутрь, чтобы касание краем не считалось).
fn overlap_xz(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> bool {
    let shrink = |(lo, hi): (Vec3, Vec3)| {
        let m = (hi - lo) * 0.15;
        (lo + m, hi - m)
    };
    let (a, b) = (shrink(a), shrink(b));
    a.0.x < b.1.x && b.0.x < a.1.x && a.0.z < b.1.z && b.0.z < a.1.z
}

/// Глыба `a` лежит на глыбе `b`.
fn rests_on(a: &Chunk, b: &Chunk) -> bool {
    let (ba, bb) = (a.bounds(), b.bounds());
    a.center.y > b.center.y && overlap_xz(ba, bb) && ba.0.y <= bb.1.y + 0.05
}

fn on_ground(a: &Chunk) -> bool {
    a.bounds().0.y <= 0.15
}

/// Опускает висящие глыбы (снизу вверх): каждая ложится на землю или на глыбу под ней.
fn settle(chunks: &mut [Chunk]) {
    let mut order: Vec<usize> = (0..chunks.len()).collect();
    order.sort_by(|&a, &b| chunks[a].center.y.total_cmp(&chunks[b].center.y));
    for k in 0..order.len() {
        let i = order[k];
        let a = &chunks[i];
        if on_ground(a) || order[..k].iter().any(|&j| rests_on(a, &chunks[j])) {
            continue;
        }
        let (lo, hi) = a.bounds();
        let sink = (hi.y - lo.y) * 0.25;
        // Самая высокая глыба под ней, иначе земля.
        let mut floor = -0.1 + sink;
        for &j in &order[..k] {
            let bb = chunks[j].bounds();
            if overlap_xz((lo, hi), bb) {
                floor = floor.max(bb.1.y);
            }
        }
        let dy = floor - sink - lo.y;
        if dy < 0.0 {
            chunks[i].center.y += dy;
        }
    }
}

/// Глыбы из `mask`, которым не на чем лежать (ни земли, ни глыбы снизу), включая тех,
/// кто держался только на них.
pub fn loose(rock: &ChunkRock, mask: u32) -> u32 {
    let mut alive = mask;
    let mut out = 0;
    loop {
        let mut fell = 0;
        for (i, a) in rock.chunks.iter().enumerate() {
            if alive & (1 << i) == 0 || on_ground(a) {
                continue;
            }
            let held = rock
                .chunks
                .iter()
                .enumerate()
                .any(|(j, b)| j != i && alive & (1 << j) != 0 && rests_on(a, b));
            if !held {
                fell |= 1 << i;
            }
        }
        if fell == 0 {
            return out;
        }
        alive &= !fell;
        out |= fell;
    }
}

/// На глыбе `i` ничего не лежит: её можно отбить, не оставив висящих.
pub fn free(rock: &ChunkRock, mask: u32, i: usize) -> bool {
    let a = &rock.chunks[i];
    !rock
        .chunks
        .iter()
        .enumerate()
        .any(|(j, b)| j != i && mask & (1 << j) != 0 && rests_on(b, a))
}

/// Основной цвет камня (sRGB).
fn base(color: RockColor) -> [f32; 3] {
    match color {
        RockColor::Gray | RockColor::Mossy => [0.66, 0.67, 0.72],
        RockColor::Basalt => [0.46, 0.46, 0.53],
        RockColor::Sandstone => [0.76, 0.64, 0.48],
        RockColor::Black => [0.24, 0.24, 0.29],
    }
}

/// Меш оставшихся глыб (`mask`, бит i — глыба i).
pub fn mesh(rock: &ChunkRock, mask: u32) -> Mesh {
    let alive = rock
        .chunks
        .iter()
        .enumerate()
        .filter(|(i, _)| mask & (1 << i) != 0)
        .map(|(_, c)| c);
    chunks_mesh(alive, rock.color)
}

/// Меш из глыб одного цвета.
pub fn chunks_mesh<'a>(chunks: impl Iterator<Item = &'a Chunk>, color: RockColor) -> Mesh {
    // Грани коробки: номера углов против часовой стрелки снаружи.
    const FACES: [[usize; 4]; 6] = [
        [1, 3, 7, 5], // +X
        [0, 4, 6, 2], // −X
        [2, 6, 7, 3], // +Y
        [0, 1, 5, 4], // −Y
        [4, 5, 7, 6], // +Z
        [0, 2, 3, 1], // −Z
    ];
    let b = base(color);
    let mut pos = Vec::new();
    let mut nrm = Vec::new();
    let mut uv = Vec::new();
    let mut col = Vec::new();
    let mut idx = Vec::new();
    for c in chunks {
        let w = |k: usize| c.center + c.rot * c.corners[k];
        for (f, q) in FACES.iter().enumerate() {
            let (tone, tex) = c.faces[f];
            let p = q.map(w);
            let u0 = tex as f32 / TEX_VARIANTS as f32;
            let u1 = (tex + 1) as f32 / TEX_VARIANTS as f32;
            let uvs = [[u0, 1.0], [u1, 1.0], [u1, 0.0], [u0, 0.0]];
            // Рудоносная глыба: половина граней в цвете минерала (жилы видно издали).
            let rgb = match c.tint {
                Some(t) if (f + tex as usize).is_multiple_of(2) => [t[0] * tone, t[1] * tone, t[2] * tone],
                _ => [b[0] * tone, b[1] * tone, b[2] * tone],
            };
            let lin = Color::srgb(rgb[0], rgb[1], rgb[2]).to_linear();
            // Два треугольника со своими нормалями: неровная грань ломается по диагонали.
            for tri in [[0usize, 1, 2], [0, 2, 3]] {
                let n = (p[tri[1]] - p[tri[0]])
                    .cross(p[tri[2]] - p[tri[0]])
                    .normalize_or(Vec3::Y);
                let start = pos.len() as u32;
                for &k in &tri {
                    pos.push(p[k].to_array());
                    nrm.push(n.to_array());
                    uv.push(uvs[k]);
                    col.push([lin.red, lin.green, lin.blue, 1.0]);
                }
                idx.extend_from_slice(&[start, start + 1, start + 2]);
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nrm)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
    .with_inserted_indices(Indices::U32(idx))
}

/// Атлас текстур граней: пятна трёх тонов крупными пикселями, светлая обводка по краю
/// (рёбра как у референса), у части — тёмная трещинка. Цвет даёт вершина.
pub fn texture() -> Image {
    texture_with(false)
}

/// Как `texture`, но `clean`: почти ровный тон без крапин и трещин, только светлая кромка (шахта).
pub fn texture_with(clean: bool) -> Image {
    let (w, h) = (TEX * TEX_VARIANTS, TEX);
    let mut px = vec![[255u8; 4]; (w * h) as usize];
    let hash = |x: u32, y: u32, k: u32| {
        let mut v = x.wrapping_mul(374_761_393)
            ^ y.wrapping_mul(668_265_263)
            ^ k.wrapping_mul(2_246_822_519);
        v = (v ^ (v >> 13)).wrapping_mul(1_274_126_177);
        (v ^ (v >> 16)) % 100
    };
    for t in 0..TEX_VARIANTS {
        for y in 0..TEX {
            for x in 0..TEX {
                let edge = x == 0 || y == 0 || x == TEX - 1 || y == TEX - 1;
                let inner = x == 1 || y == 1 || x == TEX - 2 || y == TEX - 2;
                // Пятна: шум по клеткам 3x3 и 2x2, три тона.
                let blob = (hash(x / 3, y / 3, t * 7 + 1)
                    + hash(x.div_ceil(2), (y + 2) / 2, t * 7 + 2))
                    / 2;
                let mut l = match blob {
                    0..=30 => 0.56,
                    31..=68 => 0.68,
                    _ => 0.80,
                };
                // Редкие светлые крапины и тёмные точки.
                if clean {
                    l = if blob > 60 { 0.78 } else { 0.74 };
                }
                let s = hash(x, y, t * 7 + 3);
                if clean {
                } else if s < 4 {
                    l = 0.46;
                } else if s > 96 {
                    l = 0.9;
                }
                if edge {
                    l = 1.0;
                } else if inner && (x == TEX - 2 || y == TEX - 2) {
                    // Под светлой кромкой снизу и справа лёгкая тень: ребро выглядит объёмным.
                    l *= 0.75;
                }
                px[(y * w + t * TEX + x) as usize] = {
                    let v = (255.0 * l) as u8;
                    [v, v, v, 255]
                };
            }
        }
        // Трещинка у половины вариантов: ломаная тёмная линия от края.
        if t % 2 == 1 && !clean {
            let (mut x, mut y) = (2 + hash(t, 0, 9) % 6, 2u32);
            while y < TEX - 3 {
                px[(y * w + t * TEX + x) as usize] = [120, 120, 120, 255];
                y += 1;
                if hash(x, y, t) < 45 && x + 1 < TEX - 2 {
                    x += 1;
                } else if hash(x, y, t + 50) < 30 && x > 2 {
                    x -= 1;
                }
            }
        }
    }
    let mut img = Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        px.into_iter().flatten().collect(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::nearest();
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rocks_have_many_chunks_and_no_nan() {
        let mut rng = Rng::new(5);
        for big in [true, false] {
            let r = chunk_rock(&mut rng, RockColor::Gray, big);
            assert!(r.chunks.len() >= if big { 14 } else { 6 });
            let m = mesh(&r, r.full_mask());
            let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) =
                m.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!()
            };
            assert!(p.iter().flatten().all(|v| v.is_finite()));
            // Без пары глыб меш меньше.
            let less = mesh(&r, r.full_mask() & !0b110);
            assert!(less.count_vertices() < m.count_vertices());
        }
    }

    #[test]
    fn nothing_hangs_while_breaking() {
        for seed in 0..40 {
            let mut rng = Rng::new(seed);
            let r = chunk_rock(&mut rng, RockColor::Gray, seed % 2 == 0);
            let mut mask = r.full_mask();
            assert_eq!(loose(&r, mask), 0, "камень {seed} висит целым");
            while mask != 0 {
                // Отбиваем свободную глыбу, как кирка; висящих быть не должно и без осыпи.
                let i = (0..r.chunks.len())
                    .find(|&i| mask & (1 << i) != 0 && free(&r, mask, i))
                    .unwrap();
                mask &= !(1 << i);
                assert_eq!(loose(&r, mask), 0, "камень {seed}: повисло после глыбы {i}");
            }
        }
    }
}
