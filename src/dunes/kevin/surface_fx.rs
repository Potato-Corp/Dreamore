//! Песок вокруг Кевина: след под землёй, извержения, воронки, тень удара.
//!
//! - Бугор над головой: своя сетка 9x5 точек (купол 6x3 м, 0,6 м), каждая точка — высота рельефа
//!   плюс купол, края чуть ниже песка. Материал и цвета вершин те же, что у рельефа (`TerrainMat`,
//!   `terrain::node_color`, UV по миру), поэтому бугор сливается с барханами. Данные рельефа не
//!   меняются. Это дешевле, чем смещение в шейдере рельефа (в нём такой униформы нет).
//! - Песчинки и клубы пыли: один пул кубиков (`SAND_POOL`, каждый четвёртый — клуб). Из пула берут
//!   след, извержения, песок с тела и песок сверху при падении.
//! - Извержение: голова пересекла песок. Сила: обычная дуга 0,6, выныривание броска 1, удар 1,5.
//!   Песчинки летят вверх и в стороны, клубы растут и оседают, на песке остаётся воронка (плитки
//!   через дизер, растворяется за 20 с), с тела ещё 1,5 с сыплется песок.
//! - Тень у T: тёмные плитки по Байеру 4x4, растёт с 30 % до 100 % и темнеет, пока Кевин падает;
//!   вокруг T сверху сыплется песок.
//! - Рябь: пул колец из отдельных плиток через одну (дизер), кольцо растёт и пропадает.
//!
//! Бугор, кольца и тень обновляются 30 раз в секунду, воронки 2 раза, вершины меняются на месте
//! (без выделений памяти). Им не нужна рамка отсечения (`NoFrustumCulling`): точки двигаются.

use super::attack::Phase;
use super::body::Seg;
use super::model;
use super::tuning as k;
use super::Kevin;
use crate::player::Player;
use crate::world::terrain;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;

/// UV рельефа: столько метров на повтор текстуры (как в world/mod.rs).
const TERRAIN_TEXTURE_METERS: f32 = 2.0;
/// Плиток в кольце ряби (рисуется каждая вторая).
const RIPPLE_TILES: usize = 28;
/// Сетка плиток воронки и тени.
const CRATER_N: usize = 24;
const SHADOW_N: usize = 18;

/// Порог Байера 4x4 (0..1): плитка видна, если плотность больше порога.
fn bayer(x: usize, z: usize) -> f32 {
    const M: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    (M[z % 4][x % 4] as f32 + 0.5) / 16.0
}

/// Высота купола в доле `MOUND_HEIGHT`: u вдоль (−1 хвост … 1 нос), v поперёк.
pub fn dome(u: f32, v: f32) -> f32 {
    // Нос чуть круче и выше хвоста.
    let u = if u > 0.0 { u * 1.15 } else { u };
    let d = (u * u + v * v).min(1.0);
    (1.0 - d) * (1.0 - d) * (1.0 + 0.5 * d)
}

/// Плотность плиток воронки на расстоянии `r` (доля радиуса) в возрасте `age` (доля жизни).
pub fn crater_density(r: f32, age: f32) -> f32 {
    let fade = (1.0 - age).clamp(0.0, 1.0);
    let base = if r < 0.5 {
        0.85
    } else if r < 0.75 {
        0.45
    } else if r < 1.0 {
        0.25
    } else {
        0.0
    };
    base * fade
}

/// Тень удара: размер (доля полного радиуса) и темнота по доле падения.
pub fn shadow_look(fall: f32) -> (f32, f32) {
    let f = fall.clamp(0.0, 1.0);
    (k::SHADOW_START + (1.0 - k::SHADOW_START) * f, 0.35 + 0.6 * f)
}

#[derive(Component)]
struct Mound;

#[derive(Component)]
struct Ripple {
    age: f32,
    center: Vec2,
}

#[derive(Component)]
struct Crater {
    age: f32,
    life: f32,
    radius: f32,
    center: Vec2,
    redraw: f32,
    /// Высоты песка в центрах плиток (снимаются при появлении).
    heights: Box<[f32; CRATER_N * CRATER_N]>,
}

#[derive(Component)]
struct Shadow;

#[derive(Component)]
struct Chunk {
    vel: Vec3,
    age: f32,
    life: f32,
    size: f32,
    /// Клуб пыли (растёт и оседает) или песчинка (летит).
    puff: bool,
}

#[derive(Resource)]
struct Wake {
    mesh: Handle<Mesh>,
    acc: f32,
    spawn_acc: f32,
    ripple_acc: f32,
    rng: u32,
    /// Голова была под песком в прошлом кадре (для извержения при нырке и выныривании).
    was_under: bool,
    shown: bool,
    /// Песок с тела: сколько ещё сыплется, с какой силой, накопитель.
    pour: f32,
    pour_strength: f32,
    pour_acc: f32,
    debris_acc: f32,
    shadow_shown: bool,
}

impl Wake {
    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    fn range(&mut self, r: (f32, f32)) -> f32 {
        r.0 + self.rand() * (r.1 - r.0)
    }

    fn turn(&mut self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.rand() * std::f32::consts::TAU, self.rand() * std::f32::consts::TAU, self.rand() * std::f32::consts::TAU)
    }
}

fn grid_mesh(nx: usize, nz: usize) -> Mesh {
    let n = nx * nz;
    let mut idx = Vec::new();
    for z in 0..nz as u32 - 1 {
        for x in 0..nx as u32 - 1 {
            let a = z * nx as u32 + x;
            let (b, c, d) = (a + 1, a + nx as u32, a + nx as u32 + 1);
            idx.extend_from_slice(&[a, d, b, a, c, d]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32; 2]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0f32; 4]; n])
        .with_inserted_indices(Indices::U32(idx))
}

/// Меш из `tiles` отдельных квадратов (позиции пишутся при обновлении).
fn tiles_mesh(tiles: usize) -> Mesh {
    let mut idx = Vec::with_capacity(tiles * 6);
    for t in 0..tiles as u32 {
        let a = t * 4;
        idx.extend_from_slice(&[a, a + 2, a + 1, a, a + 3, a + 2]);
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; tiles * 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; tiles * 4])
        .with_inserted_indices(Indices::U32(idx))
}

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    terrain_mat: Option<Res<crate::world::TerrainMat>>,
    mut done: Local<bool>,
) {
    let Some(terrain_mat) = terrain_mat else {
        return;
    };
    if *done {
        return;
    }
    *done = true;
    let mesh = meshes.add(grid_mesh(k::MOUND_GRID.0, k::MOUND_GRID.1));
    commands.spawn((Mound, Mesh3d(mesh.clone()), MeshMaterial3d(terrain_mat.0.clone()), Transform::default(), Visibility::Hidden, NotShadowCaster, NoFrustumCulling));
    let dark = mats.add(StandardMaterial { base_color: Color::srgb(0.58, 0.46, 0.30), perceptual_roughness: 1.0, reflectance: 0.0, ..default() });
    for _ in 0..k::RIPPLES {
        commands.spawn((Ripple { age: 1e9, center: Vec2::ZERO }, Mesh3d(meshes.add(tiles_mesh(RIPPLE_TILES / 2))), MeshMaterial3d(dark.clone()), Transform::default(), Visibility::Hidden, NotShadowCaster, NoFrustumCulling));
    }
    let hole = mats.add(StandardMaterial { base_color: Color::srgb(0.42, 0.31, 0.19), perceptual_roughness: 1.0, reflectance: 0.0, ..default() });
    for _ in 0..k::CRATERS {
        commands.spawn((
            Crater { age: 1e9, life: 1.0, radius: 1.0, center: Vec2::ZERO, redraw: 0.0, heights: Box::new([0.0; CRATER_N * CRATER_N]) },
            Mesh3d(meshes.add(tiles_mesh(CRATER_N * CRATER_N))),
            MeshMaterial3d(hole.clone()),
            Transform::default(),
            Visibility::Hidden,
            NotShadowCaster,
            NoFrustumCulling,
        ));
    }
    // Тень не зависит от солнца: тёмные плитки без света.
    let shade = mats.add(StandardMaterial { base_color: Color::srgb(0.10, 0.07, 0.05), unlit: true, ..default() });
    commands.spawn((Shadow, Mesh3d(meshes.add(tiles_mesh(SHADOW_N * SHADOW_N))), MeshMaterial3d(shade), Transform::default(), Visibility::Hidden, NotShadowCaster, NoFrustumCulling));
    let sand = mats.add(StandardMaterial { base_color: Color::srgb(0.86, 0.74, 0.52), perceptual_roughness: 1.0, reflectance: 0.0, ..default() });
    let dust = mats.add(StandardMaterial { base_color: Color::srgb(0.93, 0.85, 0.68), perceptual_roughness: 1.0, reflectance: 0.0, ..default() });
    let cube = meshes.add(Cuboid::from_length(1.0));
    for i in 0..k::SAND_POOL {
        let puff = i % 4 == 0;
        commands.spawn((
            Chunk { vel: Vec3::ZERO, age: 1e9, life: 1.0, size: 0.1, puff },
            Mesh3d(cube.clone()),
            MeshMaterial3d(if puff { dust.clone() } else { sand.clone() }),
            Transform::default(),
            Visibility::Hidden,
            NotShadowCaster,
        ));
    }
    commands.insert_resource(Wake {
        mesh,
        acc: 0.0,
        spawn_acc: 0.0,
        ripple_acc: 0.0,
        rng: 0x51ed_270b,
        shown: false,
        was_under: true,
        pour: 0.0,
        pour_strength: 0.0,
        pour_acc: 0.0,
        debris_acc: 0.0,
        shadow_shown: false,
    });
}

/// Виден ли след сейчас и где голова.
fn wake_at(kevin: &Kevin, player: Vec3) -> Option<(Vec2, f32)> {
    let h = kevin.head.pos;
    let on = kevin.active && kevin.head_underground() && kevin.head.speed > 1.0 && h.xz().distance(player.xz()) < k::WAKE_RANGE;
    on.then_some((h.xz(), kevin.head.yaw))
}

type ChunkItem = (&'static mut Chunk, &'static mut Transform, &'static mut Visibility);
type MoundOnly = (With<Mound>, Without<Chunk>, Without<Ripple>, Without<Crater>, Without<Shadow>);
type RippleItem = (&'static mut Ripple, &'static Mesh3d, &'static mut Visibility);
type RippleOnly = (Without<Mound>, Without<Chunk>, Without<Crater>, Without<Shadow>);
type CraterItem = (&'static mut Crater, &'static Mesh3d, &'static mut Visibility);
type CraterOnly = (Without<Mound>, Without<Chunk>, Without<Ripple>, Without<Shadow>);
type ShadowItem = (&'static Mesh3d, &'static mut Visibility);
type FxQueries<'w, 's> = (Query<'w, 's, CraterItem, CraterOnly>, Query<'w, 's, ShadowItem, ShadowOnly>, Query<'w, 's, (&'static Seg, &'static GlobalTransform)>);
type ShadowOnly = (With<Shadow>, Without<Mound>, Without<Chunk>, Without<Ripple>, Without<Crater>);

/// Что нового родить из пула песка.
#[derive(Clone, Copy)]
enum Burst {
    /// Извержение: центр, высота песка, сила, куда плыла голова.
    Erupt { at: Vec2, ground: f32, strength: f32, fwd: Vec2 },
}

/// Извержение из пула: песчинки вверх и в стороны, клубы пыли вокруг.
fn erupt(wake: &mut Wake, chunks: &mut Query<ChunkItem, Without<Mound>>, b: Burst) {
    let Burst::Erupt { at, ground, strength: s, fwd } = b;
    let mut grains = (k::ERUPT_CHUNKS as f32 * s) as usize;
    let mut puffs = (k::ERUPT_PUFFS as f32 * s) as usize;
    let lift = s.sqrt();
    for (mut ch, mut tf, mut vis) in chunks.iter_mut() {
        if grains == 0 && puffs == 0 {
            break;
        }
        if ch.age < ch.life || (ch.puff && puffs == 0) || (!ch.puff && grains == 0) {
            continue;
        }
        let a = wake.rand() * std::f32::consts::TAU;
        let dir = Vec2::from_angle(a);
        ch.age = 0.0;
        if ch.puff {
            puffs -= 1;
            let p = at + dir * k::RADIUS_HEAD * wake.range((0.4, 1.7));
            let out = dir * wake.range((0.8, 3.0)) * lift + fwd * 1.0;
            ch.life = wake.range((1.6, 2.6)) * (0.8 + 0.2 * s);
            ch.size = wake.range(k::ERUPT_PUFF_SIZE) * (0.7 + 0.3 * s);
            ch.vel = Vec3::new(out.x, wake.range((1.0, 3.0)) * lift, out.y);
            tf.translation = Vec3::new(p.x, ground + 0.3 + wake.rand() * 2.5 * s, p.y);
        } else {
            grains -= 1;
            let p = at + dir * k::RADIUS_HEAD * wake.range((0.2, 1.3));
            let out = dir * wake.range(k::ERUPT_OUT) * lift + fwd * 2.0;
            ch.life = 4.0;
            ch.size = wake.range(k::ERUPT_CHUNK_SIZE);
            ch.vel = Vec3::new(out.x, wake.range(k::ERUPT_UP) * lift, out.y);
            tf.translation = Vec3::new(p.x, ground + 0.2, p.y);
        }
        tf.rotation = wake.turn();
        tf.scale = Vec3::splat(ch.size);
        vis.set_if_neq(Visibility::Inherited);
    }
}

/// Одна песчинка (или клуб) из пула в точке `p` со скоростью `vel`.
fn grain(wake: &mut Wake, chunks: &mut Query<ChunkItem, Without<Mound>>, p: Vec3, vel: Vec3, size: f32, puff: bool, life: f32) {
    if let Some((mut ch, mut tf, mut vis)) = chunks.iter_mut().find(|(ch, _, _)| ch.age >= ch.life && ch.puff == puff) {
        ch.age = 0.0;
        ch.life = life;
        ch.size = size;
        ch.vel = vel;
        tf.translation = p;
        tf.rotation = wake.turn();
        tf.scale = Vec3::splat(size);
        vis.set_if_neq(Visibility::Inherited);
    }
}

#[allow(clippy::too_many_arguments)]
fn update(
    time: Res<Time>,
    kevin: Res<Kevin>,
    wake: Option<ResMut<Wake>>,
    player: Query<&Transform, (With<Player>, Without<Chunk>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mound: Query<&mut Visibility, MoundOnly>,
    mut chunks: Query<ChunkItem, Without<Mound>>,
    mut ripples: Query<RippleItem, RippleOnly>,
    (mut craters, mut shadow, segs): FxQueries,
) {
    let (Some(mut wake), Ok(ptf)) = (wake, player.single()) else {
        return;
    };
    let wake = &mut *wake;
    let dt = time.delta_secs() * kevin.time_scale;
    let at = wake_at(&kevin, ptf.translation);
    // Голова пересекла песок (вынырнула или зарылась) — извержение, воронка, кольцо.
    let head = kevin.head.pos;
    let ground = terrain::surface_y(head.x, head.z);
    let under = head.y < ground;
    let near = head.xz().distance(ptf.translation.xz()) < k::WAKE_RANGE * 2.5;
    let crossed = kevin.active && under != wake.was_under && near;
    wake.was_under = under;
    if crossed {
        let strength = match kevin.attack.as_ref().map(|a| a.phase) {
            Some(Phase::Rise) => k::ERUPT_BREACH,
            Some(Phase::Dive) => k::ERUPT_SLAM,
            _ => k::ERUPT_ARC,
        };
        let fwd = kevin.head.dir().xz().normalize_or(Vec2::Y);
        erupt(wake, &mut chunks, Burst::Erupt { at: head.xz(), ground, strength, fwd });
        if under {
            crate::sound::play_at(crate::sound::SfxId::KevinBurrow, head);
        } else {
            wake.pour = k::POUR_SECS;
            wake.pour_strength = strength.min(1.2);
        }
        // Воронка: старейшая из пула.
        if let Some((mut c, _, _)) = craters.iter_mut().max_by(|a, b| (a.0.age / a.0.life).total_cmp(&(b.0.age / b.0.life))) {
            let radius = k::CRATER_RADIUS * strength.sqrt();
            c.age = 0.0;
            c.life = k::CRATER_LIFE * strength.min(1.0);
            c.radius = radius;
            c.center = head.xz();
            c.redraw = 0.0;
            let tile = radius * 2.0 / CRATER_N as f32;
            for iz in 0..CRATER_N {
                for ix in 0..CRATER_N {
                    let p = c.center + Vec2::new((ix as f32 + 0.5) * tile - radius, (iz as f32 + 0.5) * tile - radius);
                    c.heights[iz * CRATER_N + ix] = terrain::surface_y(p.x, p.y);
                }
            }
        }
        if let Some((mut r, _, _)) = ripples.iter_mut().find(|(r, _, _)| r.age >= k::RIPPLE_LIFE) {
            r.age = 0.0;
            r.center = head.xz();
        }
    }

    // Песок сыплется с тела там, где оно выходит из песка (сегменты невысоко над землёй).
    if wake.pour > 0.0 && kevin.visible() {
        let left = wake.pour / k::POUR_SECS;
        wake.pour = (wake.pour - dt).max(0.0);
        wake.pour_acc += dt * k::POUR_RATE * wake.pour_strength * left;
        let mut pts = [(Vec3::ZERO, 0.0f32); k::SEGMENTS];
        let mut n = 0;
        if wake.pour_acc >= 1.0 {
            for (s, g) in &segs {
                let c = g.translation();
                let h = c.y - terrain::surface_y(c.x, c.z);
                if (0.3..9.0).contains(&h) && n < pts.len() {
                    pts[n] = (c, model::radius(s.0));
                    n += 1;
                }
            }
        }
        while wake.pour_acc >= 1.0 {
            wake.pour_acc -= 1.0;
            if n == 0 {
                wake.pour_acc = 0.0;
                break;
            }
            let (c, r) = pts[((wake.rand() * n as f32) as usize).min(n - 1)];
            let a = wake.rand() * std::f32::consts::TAU;
            let side = Vec3::new(a.cos(), wake.rand() * 0.6, a.sin()).normalize();
            let puff = wake.rand() < 0.15;
            let size = if puff { wake.range((0.5, 1.1)) } else { wake.range((0.1, 0.26)) };
            let vel = side * wake.range((0.5, 2.0)) - Vec3::Y * 0.5;
            grain(wake, &mut chunks, c + side * r * 0.9, vel, size, puff, if puff { 1.0 } else { 3.0 });
        }
    } else {
        wake.pour = 0.0;
    }

    // Тень у T и песок сверху, пока Кевин зависает и падает.
    let falling = kevin.attack.as_ref().and_then(|a| Some((a.target?, a.fall_progress()?)));
    if let Some((t, f)) = falling {
        wake.debris_acc += dt * k::DEBRIS_RATE;
        while wake.debris_acc >= 1.0 {
            wake.debris_acc -= 1.0;
            let p = t.xz() + Vec2::from_angle(wake.rand() * std::f32::consts::TAU) * k::DEBRIS_RADIUS * wake.rand().sqrt();
            let y = terrain::surface_y(p.x, p.y) + wake.range((7.0, 16.0));
            let size = wake.range((0.12, 0.3));
            grain(wake, &mut chunks, Vec3::new(p.x, y, p.y), Vec3::new(0.0, -2.0, 0.0), size, false, 4.0);
        }
        if let Ok((mesh, mut vis)) = shadow.single_mut() {
            let (scale, dark) = shadow_look(f);
            if let Some(mut m) = meshes.get_mut(&mesh.0) {
                write_shadow(&mut m, t.xz(), k::SHADOW_RADIUS * scale, dark);
            }
            vis.set_if_neq(Visibility::Inherited);
        }
        wake.shadow_shown = true;
    } else if wake.shadow_shown {
        wake.shadow_shown = false;
        if let Ok((_, mut vis)) = shadow.single_mut() {
            vis.set_if_neq(Visibility::Hidden);
        }
    }

    // Воронки растворяются (перерисовка 2 раза в секунду).
    for (mut c, mesh, mut vis) in &mut craters {
        if c.age >= c.life {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        c.age += dt;
        c.redraw -= dt;
        if c.redraw > 0.0 {
            continue;
        }
        c.redraw = 0.5;
        if let Some(mut m) = meshes.get_mut(&mesh.0) {
            write_crater(&mut m, &c);
        }
        vis.set_if_neq(if c.age < c.life { Visibility::Inherited } else { Visibility::Hidden });
    }

    let any_alive = chunks.iter().any(|(c, _, _)| c.age < c.life) || ripples.iter().any(|(r, _, _)| r.age < k::RIPPLE_LIFE);
    if at.is_none() && !wake.shown && !any_alive {
        return;
    }
    wake.shown = at.is_some();
    if let Ok(mut v) = mound.single_mut() {
        v.set_if_neq(if at.is_some() { Visibility::Inherited } else { Visibility::Hidden });
    }

    // Песчинки и клубы летят каждый кадр (дешево), рождаются вдоль следа.
    if let Some((c, yaw)) = at {
        wake.spawn_acc += dt * k::WAKE_CHUNK_RATE * (kevin.head.speed / k::SPEED_TRACKING).clamp(0.3, 1.0);
        let fwd = Vec2::new(yaw.sin(), yaw.cos());
        while wake.spawn_acc >= 1.0 {
            wake.spawn_acc -= 1.0;
            let along = (wake.rand() - 0.7) * k::MOUND_LEN;
            let across = (wake.rand() - 0.5) * k::MOUND_WIDTH * 1.2;
            let p = c + fwd * along + fwd.perp() * across;
            let up = wake.range(k::WAKE_CHUNK_UP);
            let side = fwd.perp() * across.signum() * (0.5 + wake.rand() * 1.5);
            let puff = wake.rand() < 0.25;
            let y = terrain::surface_y(p.x, p.y) + 0.1;
            if puff {
                grain(wake, &mut chunks, Vec3::new(p.x, y, p.y), Vec3::new(side.x * 0.4, 0.6, side.y * 0.4), 0.35, true, 0.7);
            } else {
                let size = k::WAKE_CHUNK_SIZE * (0.7 + wake.rand() * 0.6);
                grain(wake, &mut chunks, Vec3::new(p.x, y, p.y), Vec3::new(side.x, up, side.y), size, false, 1.5);
            }
        }
    }
    for (mut ch, mut tf, mut vis) in &mut chunks {
        if ch.age >= ch.life {
            continue;
        }
        ch.age += dt;
        if ch.puff {
            // Клуб растёт, тормозит и к концу сжимается (без прозрачности).
            let t = (ch.age / ch.life).min(1.0);
            let shrink = if t > 0.65 { (1.0 - t) / 0.35 } else { 1.0 };
            let s = ch.size * (1.0 + 1.5 * t) * shrink;
            tf.scale = Vec3::new(s, s * 0.75, s);
            ch.vel *= 1.0 - (1.6 * dt).min(1.0);
        } else {
            ch.vel.y -= 9.8 * dt;
        }
        tf.translation += ch.vel * dt;
        let ground = terrain::surface_y(tf.translation.x, tf.translation.z);
        if ch.age >= ch.life || (!ch.puff && ch.vel.y < 0.0 && tf.translation.y < ground) {
            ch.age = ch.life;
            vis.set_if_neq(Visibility::Hidden);
        }
    }

    // Бугор и кольца — 30 раз в секунду.
    wake.acc += dt;
    if wake.acc < 1.0 / k::WAKE_HZ {
        return;
    }
    let step = wake.acc;
    wake.acc = 0.0;
    if let Some((c, yaw)) = at {
        if let Some(mut m) = meshes.get_mut(&wake.mesh) {
            write_mound(&mut m, c, yaw);
        }
        wake.ripple_acc += step;
        if wake.ripple_acc >= k::RIPPLE_EVERY {
            wake.ripple_acc = 0.0;
            if let Some((mut r, _, _)) = ripples.iter_mut().find(|(r, _, _)| r.age >= k::RIPPLE_LIFE) {
                r.age = 0.0;
                r.center = c;
            }
        }
    }
    for (mut r, mesh, mut vis) in &mut ripples {
        if r.age >= k::RIPPLE_LIFE {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        r.age += step;
        let t = (r.age / k::RIPPLE_LIFE).min(1.0);
        let radius = 1.5 + t * (k::RIPPLE_RADIUS - 1.5);
        // Кольцо тоньше к концу; последние доли жизни — через плитку (дизер-растворение).
        let width = 0.45 * (1.0 - t) + 0.12;
        let thin = t > 0.7;
        if let Some(mut m) = meshes.get_mut(&mesh.0) {
            write_ripple(&mut m, r.center, radius, width, thin);
        }
        vis.set_if_neq(Visibility::Inherited);
    }
}

fn write_mound(m: &mut Mesh, c: Vec2, yaw: f32) {
    let (nx, nz) = k::MOUND_GRID;
    let fwd = Vec2::new(yaw.sin(), yaw.cos());
    let side = fwd.perp();
    let point = |ix: usize, iz: usize| {
        let u = ix as f32 / (nx - 1) as f32 * 2.0 - 1.0;
        let v = iz as f32 / (nz - 1) as f32 * 2.0 - 1.0;
        // Чуть впереди головы — нос бугра над ней.
        let w = c + fwd * (u * k::MOUND_LEN * 0.5 + 0.8) + side * (v * k::MOUND_WIDTH * 0.5);
        let h = dome(u, v);
        let y = terrain::surface_y(w.x, w.y) + k::MOUND_HEIGHT * h - 0.06 * (1.0 - h);
        Vec3::new(w.x, y, w.y)
    };
    if let Some(VertexAttributeValues::Float32x3(pos)) = m.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
        for iz in 0..nz {
            for ix in 0..nx {
                pos[iz * nx + ix] = point(ix, iz).to_array();
            }
        }
    }
    let pos: [[f32; 3]; 45] = match m.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(p)) if p.len() == 45 => std::array::from_fn(|i| p[i]),
        _ => return,
    };
    let at = |ix: usize, iz: usize| Vec3::from_array(pos[iz.min(nz - 1) * nx + ix.min(nx - 1)]);
    if let Some(VertexAttributeValues::Float32x3(nor)) = m.attribute_mut(Mesh::ATTRIBUTE_NORMAL) {
        for iz in 0..nz {
            for ix in 0..nx {
                let dx = at(ix + 1, iz) - at(ix.saturating_sub(1), iz);
                let dz = at(ix, iz + 1) - at(ix, iz.saturating_sub(1));
                let mut n = dz.cross(dx).normalize_or(Vec3::Y);
                if n.y < 0.0 {
                    n = -n;
                }
                nor[iz * nx + ix] = n.to_array();
            }
        }
    }
    if let Some(VertexAttributeValues::Float32x2(uv)) = m.attribute_mut(Mesh::ATTRIBUTE_UV_0) {
        for (i, p) in pos.iter().enumerate() {
            uv[i] = [p[0] / TERRAIN_TEXTURE_METERS, p[2] / TERRAIN_TEXTURE_METERS];
        }
    }
    if let Some(VertexAttributeValues::Float32x4(col)) = m.attribute_mut(Mesh::ATTRIBUTE_COLOR) {
        for (i, p) in pos.iter().enumerate() {
            let (x, z) = (p[0].round() as i32, p[2].round() as i32);
            let c = terrain::node_color(x, z, terrain::node_height(x, z), 1.0);
            col[i] = Color::srgb(c[0], c[1], c[2]).to_linear().to_f32_array();
        }
    }
}

/// Квадрат плитки (центр, полуразмер, высота) или пустая (сжата в точку).
fn tile(pos: &mut [[f32; 3]], i: usize, c: Vec2, half: f32, y: f32, on: bool) {
    let h = if on { half } else { 0.0 };
    pos[i * 4] = [c.x - h, y, c.y - h];
    pos[i * 4 + 1] = [c.x + h, y, c.y - h];
    pos[i * 4 + 2] = [c.x + h, y, c.y + h];
    pos[i * 4 + 3] = [c.x - h, y, c.y + h];
}

fn write_crater(m: &mut Mesh, c: &Crater) {
    let Some(VertexAttributeValues::Float32x3(pos)) = m.attribute_mut(Mesh::ATTRIBUTE_POSITION) else {
        return;
    };
    let size = c.radius * 2.0 / CRATER_N as f32;
    let age = c.age / c.life;
    for iz in 0..CRATER_N {
        for ix in 0..CRATER_N {
            let off = Vec2::new((ix as f32 + 0.5) * size - c.radius, (iz as f32 + 0.5) * size - c.radius);
            // Край неровный: радиус чуть гуляет по углу.
            let a = off.y.atan2(off.x);
            let edge = 0.88 + 0.12 * (a * 3.0).sin() * (a * 5.0 + 1.3).cos();
            let r = off.length() / (c.radius * edge);
            let on = crater_density(r, age) > bayer(ix, iz);
            let i = iz * CRATER_N + ix;
            tile(pos, i, c.center + off, size * 0.5, c.heights[i] + 0.04, on);
        }
    }
}

fn write_shadow(m: &mut Mesh, c: Vec2, radius: f32, dark: f32) {
    let Some(VertexAttributeValues::Float32x3(pos)) = m.attribute_mut(Mesh::ATTRIBUTE_POSITION) else {
        return;
    };
    let size = radius * 2.0 / SHADOW_N as f32;
    for iz in 0..SHADOW_N {
        for ix in 0..SHADOW_N {
            let off = Vec2::new((ix as f32 + 0.5) * size - radius, (iz as f32 + 0.5) * size - radius);
            // Чуть вытянутый эллипс, к краю светлее.
            let r = Vec2::new(off.x / 1.12, off.y).length() / radius;
            let density = if r < 1.0 { dark * (1.0 - 0.55 * r * r) } else { 0.0 };
            let p = c + off;
            tile(pos, iz * SHADOW_N + ix, p, size * 0.5, terrain::surface_y(p.x, p.y) + 0.08, density > bayer(ix, iz));
        }
    }
}

fn write_ripple(m: &mut Mesh, c: Vec2, radius: f32, width: f32, thin: bool) {
    let Some(VertexAttributeValues::Float32x3(pos)) = m.attribute_mut(Mesh::ATTRIBUTE_POSITION) else {
        return;
    };
    let tiles = RIPPLE_TILES / 2;
    for t in 0..tiles {
        // Каждая вторая плитка кольца; при растворении ещё и через одну пропадают (сжаты в точку).
        let s = t * 2;
        let gone = thin && t % 2 == 1;
        let a0 = s as f32 / RIPPLE_TILES as f32 * std::f32::consts::TAU;
        let a1 = (s + 1) as f32 / RIPPLE_TILES as f32 * std::f32::consts::TAU;
        let w = if gone { 0.0 } else { width };
        let p = |a: f32, r: f32| {
            let q = c + Vec2::from_angle(a) * r;
            Vec3::new(q.x, terrain::surface_y(q.x, q.y) + 0.05, q.y).to_array()
        };
        let (r0, r1) = (radius, radius + w);
        let a1 = if gone { a0 } else { a1 };
        pos[t * 4] = p(a0, r0);
        pos[t * 4 + 1] = p(a1, r0);
        pos[t * 4 + 2] = p(a1, r1);
        pos[t * 4 + 3] = p(a0, r1);
    }
}

pub fn plugin(app: &mut App) {
    app.add_systems(Update, (spawn.run_if(not(resource_exists::<Wake>)), update.after(super::KevinSystems)).run_if(crate::menu::in_world));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dome_is_zero_at_edges_and_peaks_inside() {
        for i in 0..=10 {
            let t = i as f32 / 10.0 * 2.0 - 1.0;
            assert!(dome(1.0, t) < 0.05 && dome(-1.0, t) < 0.05 && dome(t, 1.0) < 0.05 && dome(t, -1.0) < 1e-4);
        }
        assert!((dome(0.0, 0.0) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn mound_grid_is_9_by_5() {
        assert_eq!(k::MOUND_GRID.0 * k::MOUND_GRID.1, 45);
    }

    #[test]
    fn crater_fades_to_nothing() {
        assert!(crater_density(0.2, 0.0) > crater_density(0.9, 0.0));
        assert_eq!(crater_density(1.1, 0.0), 0.0);
        assert_eq!(crater_density(0.2, 1.0), 0.0);
        assert!(crater_density(0.2, 0.5) < crater_density(0.2, 0.1));
    }

    #[test]
    fn shadow_grows_and_darkens_while_falling() {
        let (s0, d0) = shadow_look(0.0);
        let (s1, d1) = shadow_look(1.0);
        assert!((s0 - k::SHADOW_START).abs() < 1e-5 && (s1 - 1.0).abs() < 1e-5);
        assert!(d1 > d0 && d1 <= 1.0);
    }

    #[test]
    fn eruption_fits_in_the_pool() {
        let need = ((k::ERUPT_CHUNKS + k::ERUPT_PUFFS) as f32 * k::ERUPT_SLAM) as usize;
        assert!(need < k::SAND_POOL, "{need}");
        assert!((k::ERUPT_PUFFS as f32 * k::ERUPT_SLAM) as usize <= k::SAND_POOL / 4);
    }
}
