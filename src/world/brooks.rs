//! Речки и пруды Янтарного Леса. Чистая функция зерна мира: пруды разбросаны по лесу,
//! в часть из них впадают речки. Речка начинается родником выше по склону и течёт вниз
//! к пруду, её уровень воды только опускается по течению (`level`), поэтому вода
//! не висит над землёй. Вода мелкая (по пояс), плавать в ней не нужно.
//!
//! Рельеф: `carve` прокапывает русло и дно пруда в высоте острова (`terrain::island_base`),
//! берег плавно подводится к уровню воды. Вода: плоская сетка чанка (`chunk_mesh`) на уровне
//! воды, её ставит подгрузка мира вместе с чанком. Под водой и на берегу — песок (`wet`, `shore`).

use super::CHUNK;
use super::terrain::{self, amber_weight, fbm};
use crate::patchworld::At;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::collections::HashMap;
use std::sync::RwLock;

/// Клетка поиска, м: в ней список речек и прудов, которые до неё дотягиваются.
const CELL: f32 = 16.0;
/// Кромка берега над водой, м (правки 2026-12-12c, этап D: «вода клеится к поверхности»).
/// С 0,12 м и плавным дном вода сходила на нет плёнкой по песку; теперь у воды есть край.
const LIP: f32 = 0.45;
/// Уклон берега у кромки, м на метр, одинаковый над водой и под ней. Раньше дно обрывалось ступенькой
/// сразу за кромкой: сетка рельефа метровая, и берег косой речки выходил зубцами («майнкрафт-река»,
/// правка 2026-12-16). Когда высота у кромки меняется ровно, линия воды на сетке гладкая.
const BANK: f32 = 0.9;
/// Ширина песчаной полосы вокруг воды, м.
const SAND: f32 = 2.5;
/// Дальше этого от кромки воды рельеф уже не трогается (берег + запас на крутом склоне).
const REACH: f32 = 7.0;
/// Шаг речки, м.
const STEP: f32 = 3.0;
/// Ближе этого речка не подходит ни к себе, ни к другой речке, м. Раньше она закручивалась спиралью
/// вокруг холма, витки на разной высоте сливались, и вода ложилась ступенями по рельефу —
/// «клеилась к поверхности» (правка 2026-12-16).
const APART: f32 = 16.0;
/// Круче этого речка вверх по склону не идёт, м подъёма на шаг: на круче вода — лента на горке.
const STEEP: f32 = 0.75;

struct Pond {
    c: Vec2,
    r: f32,
    level: f32,
    depth: f32,
    /// Фазы неровного края.
    phase: [f32; 3],
}

struct River {
    pts: Vec<Vec2>,
    level: Vec<f32>,
    /// Полуширина в каждой точке.
    w: Vec<f32>,
    depth: f32,
}

#[derive(Clone, Copy)]
enum Feat {
    Pond(u16),
    /// Речка и номер отрезка (от точки `seg` к `seg + 1`).
    Seg(u16, u16),
}

/// Что вода делает в точке: расстояние до кромки, уровень, глубина в середине.
#[derive(Clone, Copy)]
struct Hit {
    /// Насколько дальше кромки воды (отрицательно — внутри).
    edge: f32,
    level: f32,
    depth: f32,
    /// От середины до кромки, м.
    half: f32,
}

pub struct Brooks {
    seed: u32,
    ponds: Vec<Pond>,
    rivers: Vec<River>,
    cells: HashMap<IVec2, Vec<Feat>>,
}

static DATA: RwLock<Option<Brooks>> = RwLock::new(None);

/// Вызывает `f` с речками этого мира (строятся один раз на зерно).
fn with<R>(f: impl Fn(&Brooks) -> R) -> R {
    let seed = terrain::world_seed();
    if let Ok(g) = DATA.read()
        && let Some(b) = g.as_ref().filter(|b| b.seed == seed)
    {
        return f(b);
    }
    // Мир патча: речки — из настоящих координат мира 1, а не из окон платформы.
    let b = crate::patchworld::real(|| build(seed));
    let r = f(&b);
    if let Ok(mut g) = DATA.write() {
        *g = Some(b);
    }
    r
}

fn cell_of(p: Vec2) -> IVec2 {
    (p / CELL).floor().as_ivec2()
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Случайное 0..1 от зерна мира и номера.
fn rand(k: u32, i: u32) -> f32 {
    let mut h = k.wrapping_mul(0x9E37_79B9) ^ i.wrapping_mul(0x85eb_ca6b) ^ terrain::world_seed().wrapping_mul(0xc2b2_ae35) ^ 0x5bd1_e995;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h & 0xff_ffff) as f32 / 16_777_215.0
}

/// Высота острова без воды (в ближайшем узле).
fn base(p: Vec2) -> f32 {
    terrain::island_base(p.x.round() as i32, p.y.round() as i32)
}

/// Самое низкое место на кольце радиуса `r` вокруг `c` и самое высокое.
fn ring(c: Vec2, r: f32) -> (f32, f32) {
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for i in 0..12 {
        let h = base(c + Vec2::from_angle(i as f32 / 12.0 * std::f32::consts::TAU) * r);
        lo = lo.min(h);
        hi = hi.max(h);
    }
    (lo, hi)
}

/// Земля выше моря с запасом: в лесу суша поднята, но у кромки леса может быть берег.
fn high_land(h: f32) -> bool {
    h > crate::water::WATER_Y + 2.5
}

fn build(seed: u32) -> Brooks {
    let mut b = Brooks { seed, ponds: Vec::new(), rivers: Vec::new(), cells: HashMap::new() };
    let (forests, count) = terrain::amber_forests();
    for (fi, f) in forests[..count].iter().enumerate() {
        // Сколько прудов: чем длиннее лес, тем больше.
        let span = (f.to.min(terrain::DUNES_FROM) - f.from).max(150.0);
        let want = ((span / 85.0).round() as usize).clamp(2, 8);
        let have = b.ponds.len();
        for j in 0..want as u32 * 40 {
            if b.ponds.len() - have >= want {
                break;
            }
            let i = fi as u32 * 1000 + j;
            let dist = f.from + 70.0 + rand(1, i) * (span - 140.0).max(10.0);
            let ang = f.axis + (rand(2, i) - 0.5) * 2.0 * f.half * 0.75;
            let dir = Vec2::new(ang.sin(), -ang.cos());
            let c = dir * dist / dir.x.abs().max(dir.y.abs());
            let r = 5.0 + rand(3, i) * 5.5;
            if b.ponds.iter().any(|p| p.c.distance(c) < p.r + r + 60.0) {
                continue;
            }
            let around = (0..4).all(|k| {
                let q = c + Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_2) * (r + 10.0);
                amber_weight(q.x, q.y) > 0.95
            });
            if !around || amber_weight(c.x, c.y) < 0.95 {
                continue;
            }
            let (lo, hi) = ring(c, r);
            // На крутом склоне пруд выглядел бы ямой в горе.
            if !high_land(lo) || hi - lo > 3.5 {
                continue;
            }
            let phase = [rand(4, i), rand(5, i), rand(6, i)].map(|v| v * std::f32::consts::TAU);
            b.ponds.push(Pond { c, r, level: lo - 0.45, depth: 0.9 + rand(7, i) * 0.5, phase });
        }
    }
    // Речки: от пруда вверх по склону до родника, потом разворачиваем, чтобы текли к пруду.
    for pi in 0..b.ponds.len() {
        let n = (rand(10, pi as u32) * 2.4) as u32;
        for k in 0..n {
            let id = pi as u32 * 8 + k;
            if let Some(river) = river_to(&b.ponds, &b.rivers, pi, id) {
                b.rivers.push(river);
            }
        }
    }
    // Клетки поиска.
    for (i, p) in b.ponds.iter().enumerate() {
        let reach = p.r * 1.3 + REACH;
        add_box(&mut b.cells, p.c - Vec2::splat(reach), p.c + Vec2::splat(reach), Feat::Pond(i as u16));
    }
    for (ri, r) in b.rivers.iter().enumerate() {
        for s in 0..r.pts.len() - 1 {
            let reach = r.w[s].max(r.w[s + 1]) + REACH;
            let (a, c) = (r.pts[s], r.pts[s + 1]);
            add_box(&mut b.cells, a.min(c) - Vec2::splat(reach), a.max(c) + Vec2::splat(reach), Feat::Seg(ri as u16, s as u16));
        }
    }
    b
}

fn add_box(cells: &mut HashMap<IVec2, Vec<Feat>>, lo: Vec2, hi: Vec2, f: Feat) {
    let (a, b) = (cell_of(lo), cell_of(hi));
    for z in a.y..=b.y {
        for x in a.x..=b.x {
            cells.entry(IVec2::new(x, z)).or_default().push(f);
        }
    }
}

/// Речка, впадающая в пруд `pi`. `None`, если вышла слишком короткой.
fn river_to(ponds: &[Pond], rivers: &[River], pi: usize, id: u32) -> Option<River> {
    let pond = &ponds[pi];
    let a0 = rand(11, id) * std::f32::consts::TAU;
    let mut dir = Vec2::from_angle(a0);
    let mut p = pond.c + dir * pond.r * 0.85;
    let mut pts = vec![p];
    let len = 60.0 + rand(12, id) * 170.0;
    let steps = (len / STEP) as usize;
    for s in 0..steps {
        let g = Vec2::new(base(p + Vec2::X * 2.0) - base(p - Vec2::X * 2.0), base(p + Vec2::Y * 2.0) - base(p - Vec2::Y * 2.0));
        let uphill = g.normalize_or(dir);
        // Петляет: поворот по шуму, своему у каждой речки.
        let bend = (fbm(p.x * 0.02 + id as f32 * 13.1, p.y * 0.02, 2, 931) - 0.5) * 1.4;
        let want = Vec2::from_angle(bend * 0.35).rotate(dir * 0.75 + uphill * 0.45);
        dir = want.normalize_or(dir);
        let next = p + dir * STEP;
        let others = ponds.iter().enumerate().any(|(j, q)| j != pi && q.c.distance(next) < q.r + 14.0);
        // Своего пруда не касаться снова (речка не должна завернуть в него же).
        let back = s > 4 && pond.c.distance(next) < pond.r + 6.0;
        // Свои прежние витки (кроме последних шагов) и чужие речки.
        let old = pts.len().saturating_sub((APART / STEP) as usize + 2);
        let touch = pts[..old].iter().chain(rivers.iter().flat_map(|r| &r.pts)).any(|q| q.distance(next) < APART);
        let steep = base(next) - base(p) > STEEP;
        if amber_weight(next.x, next.y) < 0.9 || !high_land(base(next)) || others || back || touch || steep {
            break;
        }
        p = next;
        pts.push(p);
    }
    if pts.len() < 9 {
        return None;
    }
    pts.reverse();
    let n = pts.len();
    let full = 1.5 + rand(13, id) * 0.8;
    let w: Vec<f32> = (0..n).map(|i| (full * (0.8 + 0.4 * i as f32 / n as f32) * smooth((i as f32 + 2.0) / 5.0)).max(0.35)).collect();
    // Уровень воды только опускается и не выше земли по сторонам русла.
    let mut level = Vec::with_capacity(n);
    let mut last = f32::MAX;
    for i in 0..n {
        let side = if i + 1 < n { (pts[i + 1] - pts[i]).perp().normalize_or(Vec2::X) } else { (pts[i] - pts[i - 1]).perp().normalize_or(Vec2::X) };
        let low = base(pts[i]).min(base(pts[i] + side * w[i])).min(base(pts[i] - side * w[i]));
        last = last.min(low - 0.4);
        level.push(last.max(pond.level));
    }
    // Ровный уклон без ступенек: среднее по нескольким шагам вниз по течению. Оно не выше прежнего
    // уровня, поэтому вода остаётся ниже берегов и по-прежнему течёт только вниз.
    let mut level: Vec<f32> = (0..n).map(|i| level[i..(i + 5).min(n)].iter().sum::<f32>() / (n - i).min(5) as f32).collect();
    // У пруда уровень плавно сходится с прудом.
    let tail = 8.min(n);
    for k in 0..tail {
        let i = n - tail + k;
        let t = (k + 1) as f32 / tail as f32;
        level[i] += (pond.level - level[i]) * t * t;
    }
    Some(River { pts, level, w, depth: 0.85 + rand(14, id) * 0.25 })
}

impl Brooks {
    fn hit(&self, f: Feat, p: Vec2) -> Hit {
        match f {
            Feat::Pond(i) => {
                let q = &self.ponds[i as usize];
                let v = p - q.c;
                let a = v.y.atan2(v.x);
                let r = q.r * (1.0 + 0.12 * (2.0 * a + q.phase[0]).sin() + 0.08 * (3.0 * a + q.phase[1]).sin() + 0.05 * (5.0 * a + q.phase[2]).sin());
                let d = v.length();
                Hit { edge: d - r, level: q.level, depth: q.depth, half: r }
            }
            Feat::Seg(ri, s) => {
                let r = &self.rivers[ri as usize];
                let s = s as usize;
                let (a, b) = (r.pts[s], r.pts[s + 1]);
                let ab = b - a;
                let k = ((p - a).dot(ab) / ab.length_squared().max(1e-4)).clamp(0.0, 1.0);
                let d = p.distance(a + ab * k);
                // Родник не уже сетки рельефа, иначе он рвётся на лужицы.
                let w = (r.w[s] + (r.w[s + 1] - r.w[s]) * k).max(if OLD_BANKS.get() { 0.0 } else { 0.8 });
                let level = r.level[s] + (r.level[s + 1] - r.level[s]) * k;
                Hit { edge: d - w, level, depth: r.depth * (w / 1.3).min(1.0), half: w }
            }
        }
    }

    fn feats(&self, p: Vec2) -> &[Feat] {
        self.cells.get(&cell_of(p)).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Ближайшая к точке вода (по кромке).
    fn nearest(&self, p: Vec2) -> Option<Hit> {
        self.feats(p).iter().map(|&f| self.hit(f, p)).min_by(|a, b| a.edge.total_cmp(&b.edge))
    }
}

thread_local! {
    static OLD_BANKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Считать `f` по берегам, какими они были до правки 2026-12-16. Только для выбора мест построек:
/// с новыми берегами в части миров появлялся лишний мост, номера построек сдвигались, а по номерам
/// в сохранении записано, какие сундуки уже открыты.
pub fn old_banks<R>(f: impl FnOnce() -> R) -> R {
    let was = OLD_BANKS.replace(true);
    let out = f();
    OLD_BANKS.set(was);
    out
}

/// Прежний берег: доля до кромки `t` в четвёртой степени и полка 0,3 м над водой.
fn old_bank(hit: Hit, h: f32) -> Option<f32> {
    const LIP: f32 = 0.3;
    let bank = SAND + 0.6 * (h - hit.level).clamp(0.0, 6.0);
    if hit.edge < 0.0 {
        Some(hit.level + LIP - (hit.depth + LIP) * (1.0 - ((hit.edge + hit.half) / hit.half).powi(4)))
    } else if hit.edge < bank {
        Some(hit.level + LIP + (h - hit.level - LIP) * smooth(hit.edge / bank))
    } else {
        None
    }
}

/// Рельеф `h` с руслами и прудами. Вне леса возвращает `h` как есть.
pub fn carve(x: f32, z: f32, h: f32) -> f32 {
    with(|b| {
        let p = Vec2::new(x, z);
        let mut out: Option<f32> = None;
        for &f in b.feats(p) {
            let hit = b.hit(f, p);
            let d = hit.edge;
            let v = if OLD_BANKS.get() {
                let Some(v) = old_bank(hit, h) else { continue };
                v
            } else if d < 0.0 {
                // Дно: у кромки ровный уклон, к середине выходит на полную глубину.
                hit.level - hit.depth * (BANK * -d / hit.depth).tanh()
            } else if d < REACH {
                // Низкая земля у воды поднята до берега, высокая срезана склоном, который вдали круче.
                let land = h + (hit.level + LIP - h).max(0.0) * (1.0 - smooth(d / REACH));
                land.min(hit.level + BANK * d + 0.1 * d * d)
            } else {
                continue;
            };
            out = Some(out.map_or(v, |o: f32| o.min(v)));
        }
        out.unwrap_or(h)
    })
}

/// Уровень воды речки или пруда, если точка в воде или у самой кромки.
pub fn level_at(x: f32, z: f32) -> Option<f32> {
    match crate::patchworld::at(x, z) {
        At::Normal => {}
        At::Platform => return None,
        // У края окна рельеф уже не настоящий: воды там нет.
        At::Window(w) if w.edge < 1.0 => return None,
        At::Window(w) => return crate::patchworld::real(|| level_at(x + w.dx as f32, z + w.dz as f32)).map(|l| l - w.lift),
    }
    with(|b| b.nearest(Vec2::new(x, z)).filter(|h| h.edge < 1.0).map(|h| h.level))
}

/// Земля высотой `h` в точке под водой речки или пруда.
pub fn wet(x: f32, z: f32, h: f32) -> bool {
    level_at(x, z).is_some_and(|l| h < l - 0.02)
}

/// Берег и дно: 1 в воде, к 0 через `SAND` м от кромки.
pub fn shore(x: f32, z: f32) -> f32 {
    match crate::patchworld::at(x, z) {
        At::Normal => {}
        At::Platform => return 0.0,
        At::Window(w) => return crate::patchworld::real(|| shore(x + w.dx as f32, z + w.dz as f32)) * w.edge,
    }
    with(|b| b.nearest(Vec2::new(x, z)).map_or(0.0, |h| 1.0 - smooth(h.edge / SAND)))
}

/// Есть ли в чанке речки или пруды (по клеткам поиска).
fn chunk_has_water(c: IVec2) -> bool {
    if crate::patchworld::mapping() {
        return crate::patchworld::chunk_shift(c).is_some_and(|d| crate::patchworld::real(|| chunk_has_water(c + d)));
    }
    with(|b| {
        let lo = cell_of(Vec2::new((c.x * CHUNK) as f32, (c.y * CHUNK) as f32));
        let hi = cell_of(Vec2::new(((c.x + 1) * CHUNK) as f32, ((c.y + 1) * CHUNK) as f32));
        (lo.y..=hi.y).any(|z| (lo.x..=hi.x).any(|x| b.cells.contains_key(&IVec2::new(x, z))))
    })
}

/// Сетка воды речек и прудов чанка, `None`, если их там нет.
pub fn chunk_mesh(c: IVec2) -> Option<Mesh> {
    if !chunk_has_water(c) {
        return None;
    }
    let size = (CHUNK + 1) as usize;
    let (ox, oz) = (c.x * CHUNK, c.y * CHUNK);
    let mut lv = Vec::with_capacity(size * size);
    let mut hs = Vec::with_capacity(size * size);
    for z in 0..=CHUNK {
        for x in 0..=CHUNK {
            let (wx, wz) = (ox + x, oz + z);
            lv.push(level_at(wx as f32, wz as f32));
            hs.push(terrain::node_height(wx, wz));
        }
    }
    let (mut positions, mut uvs, mut colors, mut indices) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for z in 0..CHUNK as usize {
        for x in 0..CHUNK as usize {
            let corners = [z * size + x, z * size + x + 1, (z + 1) * size + x + 1, (z + 1) * size + x];
            // С запасом на накат: вода поднимается до 0,12 м (`water::pond_lift`).
            let wet = corners.iter().any(|&i| lv[i].is_some_and(|l| hs[i] < l + 0.14));
            if !wet {
                continue;
            }
            let top = corners.iter().filter_map(|&i| lv[i]).fold(f32::MIN, f32::max);
            let base = positions.len() as u32;
            for (k, &i) in corners.iter().enumerate() {
                let (dx, dz) = [(0, 0), (1, 0), (1, 1), (0, 1)][k];
                let (wx, wz) = ((ox + (x + dx) as i32) as f32, (oz + (z + dz) as i32) as f32);
                let y = lv[i].unwrap_or(top);
                positions.push([wx, y, wz]);
                uvs.push([wx * 0.25, wz * 0.25]);
                // Глубина в красном канале — как у моря (`water::water_chunk_mesh`).
                colors.push([(y - hs[i]).max(0.0), 0.0, 0.0, 1.0]);
            }
            indices.extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
        }
    }
    if indices.is_empty() {
        return None;
    }
    let normals = vec![[0.0, 1.0, 0.0]; positions.len()];
    Some(
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
            .with_inserted_indices(Indices::U32(indices)),
    )
}

/// Материал воды речек и прудов — морская вода (`water.wesl`, правки 2026-12-11b, этап D: «ТАКАЯ же,
/// как в пальмовом биоме»), но с ровными волнами пруда. `plants` — растения на дне и у берега
/// (шейдер травы: качаются, каждая точка в своей фазе).
#[derive(Resource)]
pub struct BrookMat(pub Handle<crate::water::WaterMaterial>, pub Handle<crate::nature::FoliageMaterial>);

pub fn setup_material(
    mut commands: Commands,
    mut mats: ResMut<Assets<crate::water::WaterMaterial>>,
    mut foliage: ResMut<Assets<crate::nature::FoliageMaterial>>,
    mut wind: ResMut<crate::nature::WindDriven>,
) {
    let plants = foliage.add(crate::nature::foliage(StandardMaterial {
        cull_mode: None,
        double_sided: true,
        perceptual_roughness: 0.8,
        reflectance: 0.05,
        ..default()
    }));
    wind.0.push(plants.clone());
    commands.insert_resource(BrookMat(
        mats.add(crate::water::WaterMaterial::pond()),
        plants,
    ));
}

/// Ставит воду речек чанка и растения на дне (убираются вместе с чанком).
pub fn spawn_chunk(commands: &mut Commands, meshes: &mut Assets<Mesh>, mat: &BrookMat, c: IVec2, mesh: Mesh, plants: Option<Plants>) {
    commands.spawn((
        super::ChunkOf(c),
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(mat.0.clone()),
        Transform::default(),
        bevy::camera::visibility::RenderLayers::layer(crate::water::WATER_LAYER),
        bevy::light::NotShadowCaster,
    ));
    if let Some(plants) = plants {
        commands.spawn((
            super::ChunkOf(c),
            Reeds { chunk: c, spots: plants.reeds },
            Mesh3d(meshes.add(plants.mesh)),
            MeshMaterial3d(mat.1.clone()),
            Transform::default(),
            bevy::light::NotShadowCaster,
        ));
    }
}

/// Растения чанка: сетка и где стоят заросли камыша (низ заросли).
pub struct Plants {
    pub mesh: Mesh,
    pub reeds: Vec<Vec3>,
}

/// Заросли камыша чанка, которые ещё не скошены (на сущности с сеткой растений).
#[derive(Component)]
pub struct Reeds {
    chunk: IVec2,
    pub spots: Vec<Vec3>,
}

/// Радиус и высота заросли для луча взгляда, м.
const REED_R: f32 = 0.5;
const REED_H: f32 = 1.7;

/// Ближайшая заросль на луче взгляда (низ заросли), не дальше `reach`.
pub fn reed_ray(spots: impl Iterator<Item = Vec3>, origin: Vec3, dir: Vec3, reach: f32) -> Option<Vec3> {
    let near: Vec<Vec3> = spots.filter(|s| s.xz().distance(origin.xz()) < reach + REED_R).collect();
    let mut t = 0.2;
    while t <= reach && !near.is_empty() {
        let q = origin + dir * t;
        if q.y < terrain::surface_y(q.x, q.z) {
            return None;
        }
        if let Some(s) = near.iter().find(|s| q.xz().distance(s.xz()) < REED_R && (s.y..s.y + REED_H).contains(&q.y)) {
            return Some(*s);
        }
        t += 0.1;
    }
    None
}

/// Покос камыша: круги косы (свои и чужие по сети) убирают заросли, за свои — предмет «Камыш».
pub fn mow_reeds(
    mut commands: Commands,
    cuts: Res<crate::nature::GrassCuts>,
    mut mine: MessageReader<crate::nature::CutGrass>,
    mut plants: Query<(Entity, &mut Reeds, &mut Mesh3d)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut gain: MessageWriter<crate::inventory::Gain>,
) {
    let mine: Vec<_> = mine.read().copied().collect();
    if !cuts.is_changed() {
        return;
    }
    let mut got = 0;
    for (e, mut r, mut mesh) in &mut plants {
        let Some(list) = cuts.0.get(&r.chunk) else { continue };
        let gone = |p: &Vec3| list.iter().any(|c| crate::nature::cuts_reed(c, p.xz()));
        if !r.spots.iter().any(gone) {
            continue;
        }
        got += r.spots.iter().filter(|p| mine.iter().any(|m| crate::nature::cuts_reed(&m.at.extend(m.r), p.xz()))).count();
        match chunk_plants(r.chunk, list) {
            Some(p) => {
                r.spots = p.reeds;
                mesh.0 = meshes.add(p.mesh);
            }
            None => commands.entity(e).despawn(),
        }
    }
    if let (true, Some(m)) = (got > 0, mine.last()) {
        gain.write(crate::inventory::Gain { item: crate::inventory::Item::Reed, count: got as u32 + m.extra, at: m.from, wear: 0, mods: None });
    }
}

/// Растения речек и прудов чанка (правки 2026-12-11b, этап D: «растения не видно, их мало»):
/// у кромки — заросли камыша и рогоза выше человека, на дне — густые яркие ленты-водоросли
/// почти до поверхности и розетки листьев. Расстановка — по зерну мира и клетке.
/// Скошенный камыш (`cuts`) пропускается, но случайные числа тратит: соседи не меняются.
pub fn chunk_plants(c: IVec2, cuts: &[Vec3]) -> Option<Plants> {
    use crate::nature::models::{Builder, Rng};
    if !chunk_has_water(c) {
        return None;
    }
    let mut b = Builder::default();
    let mut spots = Vec::new();
    let mut rng = Rng::new(((c.x as u64) << 32 ^ (c.y as u32 as u64)) ^ (terrain::world_seed() as u64).wrapping_mul(0x9E37_79B9));
    let (ox, oz) = ((c.x * CHUNK) as f32, (c.y * CHUNK) as f32);
    for z in 0..CHUNK {
        for x in 0..CHUNK {
            let (k, jx, jz) = (rng.next(), rng.next(), rng.next());
            let p = Vec2::new(ox + x as f32 + jx, oz + z as f32 + jz);
            let Some(level) = level_at(p.x, p.y) else { continue };
            let bed = terrain::surface_y(p.x, p.y);
            let depth = level - bed;
            let at = Vec3::new(p.x, bed - 0.03, p.y);
            if (-0.2..0.3).contains(&depth) {
                // Мелководье и сама кромка: камыш.
                if k < 0.45 {
                    if cuts.iter().any(|c| crate::nature::cuts_reed(c, p)) {
                        reeds(&mut Builder::default(), &mut rng, at);
                    } else {
                        reeds(&mut b, &mut rng, at);
                        spots.push(at);
                    }
                }
            } else if depth >= 0.3 && k < 0.75 {
                if k < 0.5 {
                    weed(&mut b, &mut rng, at, depth);
                } else {
                    rosette(&mut b, &mut rng, at);
                }
            }
        }
    }
    if b.is_empty() {
        return None;
    }
    // Качание: у дна ноль, к верхушке больше (вторая координата — метка «каждая точка в своей фазе»).
    Some(Plants { mesh: b.build_sway(|_, uv| [0.16 * uv[1] * uv[1], 0.001]), reeds: spots })
}

/// Лента из отрезков вдоль кривой `pt(s)`, s от 0 до 1: ширина `w(s)`, цвет `col(s)`.
/// Две ленты крест-накрест, чтобы стебель был виден с любой стороны.
#[allow(clippy::too_many_arguments)]
fn ribbon(b: &mut crate::nature::models::Builder, pt: impl Fn(f32) -> Vec3, w: impl Fn(f32) -> f32, col: impl Fn(f32) -> [f32; 3], face: Vec3, seg: usize, sway: f32, cross: bool) {
    let faces: &[Vec3] = if cross { &[face, Vec3::new(-face.z, 0.0, face.x)] } else { &[face] };
    for &f in faces {
        let nrm = (Vec3::Y * 0.5 + f.cross(Vec3::Y)).normalize_or(Vec3::Y);
        for i in 0..seg {
            let (s0, s1) = (i as f32 / seg as f32, (i + 1) as f32 / seg as f32);
            let (p0, p1) = (pt(s0), pt(s1));
            let (w0, w1) = (w(s0), w(s1));
            let quad = [(p0 - f * w0, s0, 0.0), (p0 + f * w0, s0, 1.0), (p1 + f * w1, s1, 1.0), (p0 - f * w0, s0, 0.0), (p1 + f * w1, s1, 1.0), (p1 - f * w1, s1, 0.0)];
            for (p, s, u) in quad {
                b.vertex(p, nrm, [u, s * sway], col(s));
            }
        }
    }
}

/// Заросль камыша: 7–12 высоких тонких стеблей, у части — коричневые початки рогоза.
fn reeds(b: &mut crate::nature::models::Builder, rng: &mut crate::nature::models::Rng, at: Vec3) {
    let n = 7 + (rng.next() * 6.0) as usize;
    for _ in 0..n {
        let off = Vec2::from_angle(rng.range(0.0, std::f32::consts::TAU)) * rng.range(0.0, 0.45);
        let base = at + Vec3::new(off.x, 0.0, off.y);
        let h = rng.range(1.1, 1.9);
        let dir = Vec2::from_angle(rng.range(0.0, std::f32::consts::TAU));
        let lean = rng.range(0.02, 0.12);
        let face = Vec3::new(-dir.y, 0.0, dir.x);
        let pt = move |s: f32| base + Vec3::Y * h * s + Vec3::new(dir.x, 0.0, dir.y) * lean * h * s * s;
        let (dark, light) = ([0.22, 0.42, 0.14], [0.62, 0.74, 0.30]);
        ribbon(b, pt, |s| 0.028 * (1.0 - s * 0.85), |s| [0, 1, 2].map(|k| dark[k] + (light[k] - dark[k]) * s), face, 4, 0.7, true);
        if rng.next() < 0.4 {
            // Початок рогоза: толстый коричневый цилиндрик чуть ниже верхушки.
            let (lo, hi) = (0.72, 0.86);
            let head = move |s: f32| pt(lo + (hi - lo) * s);
            ribbon(b, head, |s| 0.045 * (1.0 - (2.0 * s - 1.0).powi(4) * 0.6), |_| [0.42, 0.24, 0.10], face, 3, 0.7, true);
        }
    }
}

/// Пучок лент-водорослей: 5–8 широких изогнутых лент от дна почти до поверхности.
fn weed(b: &mut crate::nature::models::Builder, rng: &mut crate::nature::models::Rng, at: Vec3, depth: f32) {
    let n = 5 + (rng.next() * 4.0) as usize;
    for _ in 0..n {
        // Верхушки всегда под водой, даже когда она опускается (`pond_lift`).
        let h = (depth - 0.18) * rng.range(0.5, 0.8);
        let dir = Vec2::from_angle(rng.range(0.0, std::f32::consts::TAU));
        let lean = rng.range(0.1, 0.35);
        let face = Vec3::new(-dir.y, 0.0, dir.x);
        let base = at + Vec3::new(dir.x, 0.0, dir.y) * rng.range(0.0, 0.15);
        let (dark, light) = ([0.08, 0.30, 0.18], [0.26, 0.48, 0.26]);
        let pt = move |s: f32| base + Vec3::Y * h * s + Vec3::new(dir.x, 0.0, dir.y) * lean * h * s * s;
        ribbon(b, pt, |s| 0.11 * (1.0 - s * 0.7), |s| [0, 1, 2].map(|k| dark[k] + (light[k] - dark[k]) * s), face, 5, 1.0, false);
    }
}

/// Низкая розетка: 5–7 широких листьев лежат веером почти по дну.
fn rosette(b: &mut crate::nature::models::Builder, rng: &mut crate::nature::models::Rng, at: Vec3) {
    let n = 5 + (rng.next() * 3.0) as usize;
    let turn = rng.range(0.0, std::f32::consts::TAU);
    let size = rng.range(0.3, 0.5);
    for i in 0..n {
        let a = turn + i as f32 / n as f32 * std::f32::consts::TAU;
        let d = Vec3::new(a.cos(), 0.0, a.sin());
        let side = Vec3::new(-d.z, 0.0, d.x);
        let tip = at + d * size + Vec3::Y * size * 0.45;
        let mid = at + d * size * 0.5 + Vec3::Y * size * 0.3;
        let w = size * 0.32;
        let (base_c, tip_c) = ([0.09, 0.30, 0.18], [0.22, 0.43, 0.24]);
        let nrm = (Vec3::Y + d * 0.3).normalize();
        for (p, s, u, c) in [
            (at, 0.0, 0.5, base_c),
            (mid + side * w, 0.6, 1.0, tip_c),
            (tip, 1.0, 0.5, tip_c),
            (at, 0.0, 0.5, base_c),
            (tip, 1.0, 0.5, tip_c),
            (mid - side * w, 0.6, 0.0, tip_c),
        ] {
            b.vertex(p, nrm, [u, s * 0.3], c);
        }
    }
}

/// Сколько прудов и речек в мире (для тестов и /locate).
#[allow(dead_code)]
pub fn counts() -> (usize, usize) {
    with(|b| (b.ponds.len(), b.rivers.len()))
}

/// Точки речек для мостов (`structures`): середина отрезка, направление течения, уровень воды, номер речки.
pub fn river_samples() -> Vec<(Vec2, Vec2, f32, usize)> {
    if crate::patchworld::mapping() {
        let all = crate::patchworld::real(river_samples);
        return all.into_iter().filter_map(|(p, d, l, k)| crate::patchworld::from_real(p).map(|(q, lift)| (q, d, l - lift, k))).collect();
    }
    with(|b| {
        let mut out = Vec::new();
        for (k, r) in b.rivers.iter().enumerate() {
            for i in 0..r.pts.len().saturating_sub(1) {
                let (a, c) = (r.pts[i], r.pts[i + 1]);
                out.push(((a + c) * 0.5, (c - a).normalize_or_zero(), (r.level[i] + r.level[i + 1]) * 0.5, k));
            }
        }
        out
    })
}

/// Центры прудов (для тестов и /locate).
#[allow(dead_code)]
pub fn ponds() -> Vec<Vec2> {
    pond_list().into_iter().map(|p| p.0).collect()
}

/// Пруды: центр, радиус, уровень воды, глубина (для рыб).
pub fn pond_list() -> Vec<(Vec2, f32, f32, f32)> {
    if crate::patchworld::mapping() {
        let all = crate::patchworld::real(pond_list);
        return all.into_iter().filter_map(|(c, r, l, d)| crate::patchworld::from_real(c).map(|(q, lift)| (q, r, l - lift, d))).collect();
    }
    with(|b| b.ponds.iter().map(|p| (p.c, p.r, p.level, p.depth)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// cargo test print_ponds -- --ignored --nocapture
    #[test]
    #[ignore]
    fn print_ponds() {
        let _seed = terrain::lock_seed(12345);
        for (c, r, l, d) in pond_list().into_iter().take(6) {
            println!("POND {:.0} {:.0} r={r:.1} level={l:.2} depth={d:.2} ground={:.2}", c.x, c.y, terrain::node_height(c.x as i32, c.y as i32));
        }
    }

    #[test]
    fn scythe_cuts_only_reeds_in_its_circle() {
        let _seed = terrain::lock_seed(12345);
        let r = crate::nature::SCYTHE_CUT;
        let (c, all) = pond_list()
            .into_iter()
            .flat_map(|(p, r, ..)| [p, p + Vec2::X * r, p - Vec2::X * r, p + Vec2::Y * r, p - Vec2::Y * r])
            .map(|p| (p / CHUNK as f32).floor().as_ivec2())
            .find_map(|c| chunk_plants(c, &[]).filter(|p| p.reeds.len() > 3).map(|p| (c, p.reeds)))
            .expect("камыш у пруда");
        let at = all[0];
        let left = chunk_plants(c, &[at.xz().extend(r)]).map_or(Vec::new(), |p| p.reeds);
        // Пропали ровно те, что в круге, остальные на своих местах.
        let want: Vec<Vec3> = all.iter().copied().filter(|p| p.xz().distance(at.xz()) >= r).collect();
        assert_eq!(left, want);
        assert!(left.len() < all.len());
        // Меч и топор (0,7 м) и место кровати (1,25 м) камыш не трогают.
        for other in [0.7, 1.25] {
            assert_eq!(chunk_plants(c, &[at.xz().extend(other)]).unwrap().reeds.len(), all.len());
        }
        // Взгляд прямо в стебли находит заросль.
        let eye = at + Vec3::new(0.0, 1.5, 0.0) + Vec3::X * 0.8;
        assert_eq!(reed_ray([at].into_iter(), eye, Vec3::new(-1.0, -0.5, 0.0).normalize(), 3.6), Some(at));
        assert_eq!(reed_ray([at].into_iter(), eye, Vec3::X, 3.6), None);
    }

    #[test]
    fn forest_has_ponds_and_rivers_with_water_below_the_banks() {
        let _seed = terrain::lock_seed(12345);
        check_seeds(&[12345]);
    }

    /// Много зёрен сразу. Другие тесты ждут зерно 12345, поэтому только по одному потоку:
    /// `cargo test brooks -- --ignored --test-threads=1`.
    #[test]
    #[ignore]
    fn many_seeds() {
        let _seed = terrain::lock_seed(12345);
        check_seeds(&[0, 7, 99, 2024, 31337, 555, 42, 900_001]);
        terrain::set_world_seed(12345);
    }

    /// Лесов 2–4, начала от «в двух шагах» до «за тысячу», на разных мирах по-разному.
    #[test]
    #[ignore]
    fn forests_vary_between_worlds() {
        let (mut counts, mut near, mut far) = (std::collections::HashSet::new(), false, false);
        let _seed = terrain::lock_seed(12345);
        for seed in 0..60u32 {
            terrain::set_world_seed(seed);
            let (f, n) = terrain::amber_forests();
            assert!((2..=4).contains(&n));
            counts.insert(n);
            near |= f[..n].iter().any(|f| f.from < 400.0);
            far |= f[..n].iter().any(|f| f.from > 1000.0);
        }
        terrain::set_world_seed(12345);
        assert_eq!(counts.len(), 3);
        assert!(near && far);
    }

    /// Точки для снимков: `cargo test spots_for_shots -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn spots_for_shots() {
        let _seed = terrain::lock_seed(0);
        with(|b| {
            for p in &b.ponds {
                eprintln!("пруд {:.0} {:.0} r {:.1} вода {:.1} дно {:.1}", p.c.x, p.c.y, p.r, p.level, terrain::surface_y(p.c.x, p.c.y));
            }
            for r in &b.rivers {
                let m = r.pts[r.pts.len() / 2];
                eprintln!("речка середина {:.0} {:.0} вода {:.1} точек {}", m.x, m.y, r.level[r.pts.len() / 2], r.pts.len());
            }
        });
        terrain::set_world_seed(12345);
    }

    fn check_seeds(seeds: &[u32]) {
        for &seed in seeds {
            terrain::set_world_seed(seed);
            let (f, n) = terrain::amber_forests();
            let starts: Vec<_> = f[..n].iter().map(|f| f.from as i32).collect();
            eprintln!("зерно {seed}: лесов {n}, начала {starts:?}, пруды и речки {:?}", counts());
            let (ponds, rivers) = counts();
            assert!(ponds >= 2, "зерно {seed}: прудов {ponds}");
            assert!(rivers >= 1, "зерно {seed}: речек {rivers}");
            for c in super::ponds() {
                // Середина пруда под водой, дно ниже уровня.
                let l = level_at(c.x, c.y).unwrap();
                let h = terrain::surface_y(c.x, c.y);
                assert!(h < l - 0.5, "зерно {seed}: дно {h}, вода {l}");
                assert!(wet(c.x, c.y, h));
                assert_eq!(terrain::ground_at(c.x, c.y), terrain::Ground::Underwater);
                assert!(l > crate::water::WATER_Y + 2.0);
            }
            // Речка не касается ни себя, ни других: иначе вода на разной высоте сливается в ступени.
            with(|b| {
                for (i, r) in b.rivers.iter().enumerate() {
                    for (k, p) in r.pts.iter().enumerate() {
                        assert!(r.pts.iter().skip(k + 8).all(|q| q.distance(*p) > 9.0), "зерно {seed}: речка {i} касается себя");
                        assert!(b.rivers[..i].iter().flat_map(|o| &o.pts).all(|q| q.distance(*p) > 9.0), "зерно {seed}: речки сошлись");
                    }
                    let mid = r.pts.len() / 2;
                    let (p, l) = (r.pts[mid], r.level[mid]);
                    assert!(l - terrain::surface_y(p.x, p.y) > 0.55, "зерно {seed}: речка {i} — плёнка");
                }
            });
            // Вода течёт только вниз.
            with(|b| {
                for r in &b.rivers {
                    assert!(r.level.windows(2).all(|w| w[1] <= w[0] + 1e-4));
                }
            });
        }
        // У лагеря воды нет.
        assert!(level_at(0.0, 0.0).is_none());
        assert!(chunk_mesh(IVec2::ZERO).is_none());
    }
}
