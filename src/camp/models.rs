//! Модели лагеря и шахты из кубиков (как верстак и печь, см. craft/models.rs).
//! Кубик `VOX` = 1/8 м. Центр основания каждой модели в нуле, перёд смотрит в −Z.

use crate::hands::geo::Rgb;
use crate::hands::voxel::Vox;
use crate::nature::models::Builder;
use bevy::prelude::*;

/// Размер кубика построек лагеря, м.
pub const VOX: f32 = 0.125;

fn iv(x: i32, y: i32, z: i32) -> IVec3 {
    IVec3::new(x, y, z)
}

fn hash(a: i32, b: i32, c: i32) -> u32 {
    let mut h = (a as u32).wrapping_mul(0x8da6_b343) ^ (b as u32).wrapping_mul(0xd816_3841) ^ (c as u32).wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^ (h >> 15)
}

fn scale(c: Rgb, k: f32) -> Rgb {
    [c[0] * k, c[1] * k, c[2] * k]
}

pub fn build(m: &Vox, size: f32, noise: f32) -> Mesh {
    let mut b = Builder::default();
    m.build(&mut b, size, Vec3::ZERO, noise);
    b.build()
}

const PLANK: Rgb = [0.66, 0.46, 0.28];
const POST: Rgb = [0.44, 0.29, 0.17];
const IRON: Rgb = [0.30, 0.30, 0.33];
const IRON_LIGHT: Rgb = [0.48, 0.48, 0.52];

/// Пол беседки в кубиках: от −HALF до HALF−1.
pub const GAZEBO_HALF: i32 = 48;
/// Высота столбов беседки в кубиках.
pub const GAZEBO_POSTS: i32 = 26;

/// Беседка: дощатый пол с разводами, столбы-стволы с развилками, соломенная крыша с бахромой.
/// Перил нет — заходить можно с любой стороны.
pub fn gazebo(_doors: &[usize]) -> Mesh {
    super::smooth::gazebo()
}

/// Пуфик: мягкий круглый табурет без спинки и ножек, посередине пуговица.
pub fn chair() -> Mesh {
    // Гладкий, как пуфик-мебель (Prerelease Update Part 2): та же модель, размер беседки.
    crate::building::furniture_smooth::pouf(crate::building::furniture::WHITE_FABRIC, 3.9 * VOX, 4.0 * VOX)
}

/// Стол: круглая плоская кварцевая плита без ножек, снизу утопленное тёмное основание.
pub fn modern_table() -> Mesh {
    crate::building::furniture_smooth::tumba(crate::building::furniture::WHITE_QUARTZ, 8.6 * VOX, 6.2 * VOX, 2.0 * VOX, 4.0 * VOX)
}

/// Стог сена: высокий купол соломы с тёмными прядями.
pub fn haystack(seed: i32) -> Mesh {
    super::smooth::haystack(seed)
}

/// Фонарь «как в Minecraft»: железная клетка со светящимся ядром. `glow` — только ядро.
fn lantern_body(m: &mut Vox, at: IVec3, glow: bool) {
    if glow {
        m.block(at + iv(-1, 1, -1), at + iv(0, 3, 0), |p| if p.y % 2 == 0 { [1.0, 0.78, 0.36] } else { [1.0, 0.92, 0.6] });
        return;
    }
    // Низ и крышка.
    m.block(at + iv(-2, 0, -2), at + iv(1, 0, 1), |_| IRON);
    m.block(at + iv(-2, 4, -2), at + iv(1, 4, 1), |_| IRON);
    m.block(at + iv(-1, 5, -1), at + iv(0, 5, 0), |_| IRON_LIGHT);
    // Рёбра клетки.
    for (x, z) in [(-2, -2), (1, -2), (-2, 1), (1, 1)] {
        m.block(at + iv(x, 1, z), at + iv(x, 3, z), |_| IRON_LIGHT);
    }
}

/// Фонарь на столбе с крюком (у стогов). Возвращает (корпус, ядро) и точку света.
pub fn lantern_post() -> (Mesh, Mesh, Vec3) {
    super::smooth::lantern_post()
}

/// Фонарь на цепочке: верх в нуле (крюк в потолке), висит вниз на `chain` кубиков.
pub fn lantern_hanging(chain: i32) -> (Mesh, Mesh, Vec3) {
    super::smooth::lantern_hanging(chain)
}

/// Фонарь, стоящий на полу: (корпус, ядро, точка света).
pub fn lantern_standing() -> (Mesh, Mesh, Vec3) {
    super::smooth::lantern_standing()
}

/// Фонарь в руке.
pub fn lantern_item(m: &mut Vox) {
    lantern_body(m, iv(0, -2, 0), false);
    lantern_body(m, iv(0, -2, 0), true);
}

/// Пирс: от нуля вдоль +X, верх настила в нуле. Доски поперёк, сваи в дно, тумбы с канатом по краям,
/// на конце площадка.
pub fn pier() -> Mesh {
    super::smooth::pier()
}

/// Полуширина площадки лифта в кубиках.
pub const CAGE_HALF: i32 = 9;
/// Высота вышки лифта в вокселях (колесо над ней).
pub const HEADFRAME: i32 = 36;


/// Вышка над шахтой: четыре столба с раскосами, перекладина с колесом, тросы вниз.
/// `height` — высота столбов в кубиках, `wheel` — с колесом наверху (на поверхности).
pub fn headframe(height: i32, wheel: bool) -> Mesh {
    super::smooth::headframe(height, wheel)
}

/// Клетка лифта: дощатый пол, перила с трёх сторон (открыта сторона +Z), стойки и верхняя рама.
pub fn cage() -> Mesh {
    crate::craft::smooth::cage()
}

/// Крепь: два столба по краям хода и балка поверху (балка вдоль X, ход вдоль Z).
/// `height` — от пола до потолка, `half` — от середины до столба, м.
pub fn support(height: f32, half: f32) -> Mesh {
    super::smooth::support(height, half)
}

/// Обшивка ствола шахты: четыре дощатые стены внутрь, от `bottom` до `top` (мировые высоты),
/// полуширина `half`, центр в нуле по XZ. Доски полосами, через 3 м тёмный венец.
pub fn shaft(bottom: f32, top: f32, half: f32) -> Mesh {
    let mut b = Builder::default();
    let plank = 0.25;
    let rows = ((top - bottom) / plank).ceil() as i32;
    for side in 0..4 {
        let (a, c) = match side {
            0 => (Vec3::new(-half, 0.0, -half), Vec3::new(half, 0.0, -half)),
            1 => (Vec3::new(half, 0.0, -half), Vec3::new(half, 0.0, half)),
            2 => (Vec3::new(half, 0.0, half), Vec3::new(-half, 0.0, half)),
            _ => (Vec3::new(-half, 0.0, half), Vec3::new(-half, 0.0, -half)),
        };
        for r in 0..rows {
            let y0 = bottom + r as f32 * plank;
            let y1 = (y0 + plank).min(top);
            let ring = (y0 - bottom) % 3.0 < plank;
            let col = if ring {
                POST
            } else if hash(r, side, 3).is_multiple_of(3) {
                scale(PLANK, 0.68)
            } else if r % 2 == 0 {
                scale(PLANK, 0.8)
            } else {
                scale(PLANK, 0.74)
            };
            let (p0, p1, p2, p3) = (a.with_y(y0), c.with_y(y0), c.with_y(y1), a.with_y(y1));
            // Лицом внутрь ствола.
            b.flat(p0, p1, p2, col);
            b.flat(p0, p2, p3, col);
            // И наружу: через щель у камня не должно быть видно неба.
            b.flat(p0, p2, p1, col);
            b.flat(p0, p3, p2, col);
        }
    }
    // Колодец в камне шире обшивки: щель закрыта досками выше свода, края уходят в камень.
    const SEAL: f32 = 2.0;
    for y in [bottom + 4.0] {
        let o = half + SEAL;
        for (x0, x1, z0, z1) in [(-o, o, -o, -half), (-o, o, half, o), (-o, -half, -half, half), (half, o, -half, half)] {
            let q = [Vec3::new(x0, y, z0), Vec3::new(x1, y, z0), Vec3::new(x1, y, z1), Vec3::new(x0, y, z1)];
            let col = [0.07, 0.07, 0.08];
            b.flat(q[0], q[1], q[2], col);
            b.flat(q[0], q[2], q[3], col);
            b.flat(q[0], q[2], q[1], col);
            b.flat(q[0], q[3], q[2], col);
        }
    }
    b.build()
}

/// Половинка люка над стволом (1,25 × 2,5 м).
pub fn hatch() -> Mesh {
    super::smooth::hatch()
}

/// Дощатый настил вокруг ствола у земли (закрывает край дыры в рельефе).
pub fn collar(inner: f32, outer: f32) -> Mesh {
    super::smooth::collar(inner, outer)
}

/// Высота поставленной вручную крепи (под потолок шахты).
pub const PLACED_SUPPORT_H: f32 = 3.6;

/// Факел на столбе: держатель, палка и пламя (`flame` — только пламя). Пламя смотрит вверх.
pub fn torch(flame: bool) -> Mesh {
    super::smooth::torch(flame)
}

/// Цвета сундука: тёмные доски низа, средние, светлая рама и крышка, железо, латунь замка.
const CHEST_DARK: Rgb = [0.40, 0.26, 0.15];
const CHEST_WOOD: Rgb = [0.62, 0.42, 0.24];
const CHEST_LIGHT: Rgb = [0.86, 0.68, 0.42];
const CHEST_IRON: Rgb = [0.44, 0.45, 0.49];
const CHEST_BRASS: Rgb = [0.92, 0.76, 0.34];

/// Сундук: коричневый короб в светлой раме, выпуклая крышка из чередующихся досок,
/// серые железные полосы с заклёпками, латунный замок спереди (−Z).
pub fn chest(m: &mut Vox, shift: IVec3) {
    chest_sized(m, shift, (7, 5, 5));
}

fn chest_sized(m: &mut Vox, shift: IVec3, (w, h, d): (i32, i32, i32)) {
    let lid = (d - 2).min(4);
    let band = |x: i32| x == -w / 2 || x == w / 2 - 1;
    for y in 0..=h + lid {
        // Крышка скругляется назад и вперёд.
        let cut = if y > h { let k = y - h; k * k / 4 } else { 0 };
        m.block(iv(-w, y, -d + cut) + shift, iv(w - 1, y, d - 1 - cut) + shift, |p| {
            let q = p - shift;
            let side = q.x == -w || q.x == w - 1;
            let edge_z = q.z == -d || q.z == d - 1;
            let rivet = [1, h - 1, h + 2].contains(&q.y);
            // Лёгкая фактура дерева.
            let k = if hash(q.x / 3, q.y, q.z / 3).is_multiple_of(4) { 0.91 } else { 1.0 };
            let c = if q.y == h {
                // Щель под крышкой.
                scale(CHEST_DARK, 0.6)
            } else if band(q.x) {
                if rivet { scale(CHEST_IRON, 1.5) } else { CHEST_IRON }
            } else if q.y > h {
                // Крышка: светлые края, внутри доски через одну.
                if side {
                    CHEST_LIGHT
                } else if (q.z + d) / 2 % 2 == 0 {
                    CHEST_WOOD
                } else {
                    scale(CHEST_LIGHT, 0.9)
                }
            } else if side && edge_z || q.y == h - 1 {
                // Светлая рама: углы и верхняя обвязка.
                CHEST_LIGHT
            } else if q.y == 0 {
                CHEST_DARK
            } else if q.y * 2 < h {
                if q.y % 2 == 0 { scale(CHEST_DARK, 1.25) } else { CHEST_DARK }
            } else if q.y % 2 == 0 {
                scale(CHEST_WOOD, 0.85)
            } else {
                CHEST_WOOD
            };
            scale(c, k)
        });
    }
    m.block(iv(-1, h - 2, -d - 1) + shift, iv(0, h + 1, -d - 1) + shift, |p| {
        if p.y - shift.y == h - 1 { scale(CHEST_DARK, 0.6) } else { CHEST_BRASS }
    });
}

/// Высота сундука в мире, м.
pub const CHEST_HEIGHT: f32 = 14.0 * crate::craft::models::CELL;

pub fn chest_mesh() -> Mesh {
    crate::craft::smooth::chest()
}

/// Полка под верхним сундуком: тонкая доска и стойки на короб нижнего. Верх доски — в нуле.
pub fn chest_shelf() -> Mesh {
    crate::craft::smooth::chest_shelf()
}

/// Сколько метров на один повтор текстуры соломы.
const THATCH_REPEAT: f32 = 0.9;

/// Вальмовая крыша-пирамида: карниз на высоте `eave` (полуширина `half`), конёк выше на `rise`.
/// UV: u вдоль карниза, v вверх по скату (текстура соломы повторяется).
/// Плюс бахрома — полоса, свисающая с карниза (текстура с прозрачными кончиками).
pub fn thatch_roof(half: f32, eave: f32, rise: f32) -> (Mesh, Mesh) {
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{Indices, PrimitiveTopology};
    let top = Vec3::new(0.0, eave + rise, 0.0);
    let corners = [
        Vec3::new(-half, eave, -half),
        Vec3::new(half, eave, -half),
        Vec3::new(half, eave, half),
        Vec3::new(-half, eave, half),
    ];
    let mut pos = Vec::new();
    let mut nrm = Vec::new();
    let mut uv = Vec::new();
    let mut fpos = Vec::new();
    let mut fnrm = Vec::new();
    let mut fuv = Vec::new();
    let slope = (half * half + rise * rise).sqrt();
    let fringe = 0.32;
    for k in 0..4 {
        let (a, b) = (corners[k], corners[(k + 1) % 4]);
        let n = (b - a).cross(top - a).normalize();
        let n = if n.y < 0.0 { -n } else { n };
        let w = 2.0 * half / THATCH_REPEAT;
        let tris = [(a, [0.0, 0.0]), (b, [w, 0.0]), (top, [w * 0.5, slope / THATCH_REPEAT])];
        // Обход против часовой при взгляде снаружи.
        let order = if (b - a).cross(top - a).dot(n) > 0.0 { [0, 1, 2] } else { [0, 2, 1] };
        for i in order {
            pos.push(tris[i].0.to_array());
            nrm.push(n.to_array());
            uv.push(tris[i].1);
        }
        // Бахрома: полоса под карнизом. Верх заходит под скат (внутрь и вверх) — раньше между краем
        // крыши и бахромой оставалась щель в 4 см, снизу в неё светило небо (правки 2026-12-12c).
        let flat = Vec3::new(n.x, 0.0, n.z).normalize_or(Vec3::Z);
        let up = Vec3::Y * 0.05 - flat * 0.05;
        let down = flat * 0.05 - Vec3::Y * fringe;
        let q = [a + up, b + up, b + down, a + down];
        let quv = [[0.0, 0.0], [w, 0.0], [w, 1.0], [0.0, 1.0]];
        for i in [0, 1, 2, 0, 2, 3] {
            fpos.push(q[i].to_array());
            fnrm.push(Vec3::new(n.x, 0.2, n.z).normalize().to_array());
            fuv.push(quv[i]);
        }
    }
    let make = |p: Vec<[f32; 3]>, n: Vec<[f32; 3]>, u: Vec<[f32; 2]>| {
        let count = p.len() as u32;
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, p)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, n)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, u)
            .with_inserted_indices(Indices::U32((0..count).collect()))
    };
    (make(pos, nrm, uv), make(fpos, fnrm, fuv))
}

/// Текстура соломы 32×32: ряды связок из прядей разного тона; низ ряда темнее
/// (на него ложится следующий). `fringe` — пряди с прозрачными неровными кончиками внизу.
pub fn thatch_texture(fringe: bool) -> Image {
    use bevy::asset::RenderAssetUsages;
    use bevy::image::ImageSampler;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    let n = 32u32;
    let mut data = Vec::with_capacity((n * n * 4) as usize);
    let light: Rgb = [0.93, 0.80, 0.52];
    let mid: Rgb = [0.80, 0.65, 0.40];
    let dark: Rgb = [0.58, 0.44, 0.26];
    for y in 0..n as i32 {
        for x in 0..n as i32 {
            let row = if fringe { 0 } else { y / 8 };
            let in_row = if fringe { y } else { y % 8 };
            let strand = hash(x, row, 11);
            let tone = match strand % 4 {
                0 => light,
                1 | 2 => mid,
                _ => scale(mid, 0.9),
            };
            let shade = if fringe { 1.0 - y as f32 / n as f32 * 0.5 } else { 1.05 - in_row as f32 * 0.05 };
            let mut c = scale(tone, shade);
            if !fringe && in_row == 7 {
                c = dark;
            }
            if (x + row * 3) % 5 == 0 {
                c = scale(c, 0.85);
            }
            // Бахрома: длина каждой пряди своя, ниже — прозрачно.
            let alpha = if fringe {
                // Пряди ровнее: длина меняется плавно, без редких длинных «зубьев».
                let len = 22 + (hash(x, 3, 9) % 4) as i32 + (hash(x / 3, 5, 9) % 5) as i32;
                if y < len { 255 } else { 0 }
            } else {
                255
            };
            let to = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
            data.extend_from_slice(&[to(c[0]), to(c[1]), to(c[2]), alpha]);
        }
    }
    let mut img = Image::new(
        Extent3d { width: n, height: n, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::Descriptor(bevy::image::ImageSamplerDescriptor {
        address_mode_u: bevy::image::ImageAddressMode::Repeat,
        address_mode_v: bevy::image::ImageAddressMode::Repeat,
        ..bevy::image::ImageSamplerDescriptor::nearest()
    });
    img
}
