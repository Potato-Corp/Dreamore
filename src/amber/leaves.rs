//! Листопад в Янтарном Лесу: листья срываются с крон клёнов рядом с игроком, медленно
//! падают, кружатся и качаются, а ветер (`nature::Wind`) уносит их в сторону. Нет клёнов
//! рядом — нет и листьев; в шахте и за кромкой леса их нет.

use crate::nature::{Body, Kind, MAPLE_COLOR, Solid, Wind};
use crate::player::Player;
use crate::world::terrain;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

/// Сколько листьев всего (видна часть по весу леса).
const LEAVES: usize = 160;
/// Листья летят с клёнов не дальше стольких метров от игрока; дальше лист пропадает.
const RADIUS: f32 = 26.0;
const FAR: f32 = 34.0;
/// Где в кроне срывается лист: доля высоты ствола.
const CROWN: (f32, f32) = (0.7, 1.15);
/// Скорость сноса ветром, м/с (умножается на силу ветра).
const DRIFT: (f32, f32) = (0.7, 1.5);
/// Как часто обновлять список клёнов рядом, с.
const TREES_EVERY: f32 = 0.5;
/// Скорость падения, м/с.
const FALL: (f32, f32) = (0.55, 1.1);
/// Размер листа, м.
const SIZE: (f32, f32) = (0.10, 0.17);
/// Как быстро появляется и пропадает листопад при входе в лес и выходе, доля в секунду.
const FADE_SPEED: f32 = 0.5;

#[derive(Component)]
struct Leaf {
    fall: f32,
    /// Фаза и частота качания, радиус качания.
    phase: f32,
    freq: f32,
    sway: f32,
    /// Ось и скорость кружения.
    spin_axis: Vec3,
    spin: f32,
    /// Своя доля ветра.
    drift: f32,
    /// Позиция без качания.
    base: Vec3,
}

/// Клёны рядом с игроком: точка у корня, высота ствола, радиус кроны.
#[derive(Resource, Default)]
struct Trees {
    list: Vec<(Vec3, f32, f32)>,
    wait: f32,
}

#[derive(Resource)]
struct Leaves {
    rng: u32,
    fade: f32,
    shown: bool,
}

impl Leaves {
    fn next(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    fn range(&mut self, r: (f32, f32)) -> f32 {
        r.0 + self.next() * (r.1 - r.0)
    }
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Trees>()
        .add_systems(Startup, (spawn, spawn_veil))
        .add_systems(Update, ((find_trees, fall).chain(), veil.after(find_trees)));
}

/// Оранжевая виньетка, когда голова в кроне клёна (как тёмная под водой, просьба 2026-12-04).
#[derive(Component)]
struct LeafVeil;

fn spawn_veil(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let (w, h) = (128u32, 72u32);
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32 * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / h as f32 * 2.0 - 1.0;
            let k = (((u * u + v * v).sqrt() - 0.55) / 0.8).clamp(0.0, 1.0);
            // Ступеньками, по-пиксельному.
            let a = ((k * 4.0).floor() / 4.0 * 210.0) as u8;
            data.extend_from_slice(&[150, 62, 8, a]);
        }
    }
    let mut img = Image::new(
        bevy::render::render_resource::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::default(),
    );
    img.sampler = bevy::image::ImageSampler::nearest();
    commands.spawn((
        LeafVeil,
        ImageNode::new(images.add(img)).with_color(Color::srgba(1.0, 1.0, 1.0, 0.0)),
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
        GlobalZIndex(3),
    ));
}

/// Глаза внутри кроны ближайшего клёна: виньетка плавно проявляется, вышел — тает.
fn veil(
    time: Res<Time>,
    trees: Res<Trees>,
    camera: Query<&GlobalTransform, With<crate::player::PlayerCamera>>,
    screen: Res<crate::menu::Screen>,
    mut q: Query<&mut ImageNode, With<LeafVeil>>,
    mut amount: Local<f32>,
) {
    let inside = *screen == crate::menu::Screen::Playing
        && camera.single().is_ok_and(|c| {
            let e = c.translation();
            trees.list.iter().any(|(root, height, r)| {
                let y = e.y - root.y;
                e.xz().distance(root.xz()) < r * 0.85 && y > height * 0.45 && y < height + 2.5
            })
        });
    let goal = if inside { 1.0 } else { 0.0 };
    *amount += (goal - *amount) * (time.delta_secs() * 5.0).min(1.0);
    if let Ok(mut img) = q.single_mut() {
        let a = (*amount * 100.0).round() / 100.0;
        if (img.color.alpha() - a).abs() > 0.005 {
            img.color.set_alpha(a);
        }
    }
}

fn spawn(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    // Тона листвы клёна (nature::maple): золотистый, оранжевый, кирпичный.
    let tones = [[1.00, 0.66, 0.20], [0.92, 0.45, 0.11], [0.74, 0.25, 0.08]];
    let mats: Vec<_> = tones
        .iter()
        .map(|c| mats.add(StandardMaterial { base_color: Color::srgb(c[0], c[1], c[2]), unlit: true, alpha_mode: AlphaMode::Blend, double_sided: true, cull_mode: None, ..default() }))
        .collect();
    let mut s = Leaves { rng: 0x2545_f491, fade: 0.0, shown: false };
    let mut sizes = Vec::new();
    for i in 0..4 {
        let w = SIZE.0 + (SIZE.1 - SIZE.0) * i as f32 / 3.0;
        // Лист чуть вытянут.
        sizes.push(meshes.add(Rectangle::new(w, w * 1.3)));
    }
    for i in 0..LEAVES {
        let axis = Vec3::new(s.next() - 0.5, s.next() - 0.5, s.next() - 0.5).normalize_or(Vec3::X);
        let leaf = Leaf {
            fall: s.range(FALL),
            phase: s.next() * std::f32::consts::TAU,
            freq: s.range((0.7, 1.6)),
            sway: s.range((0.25, 0.7)),
            spin_axis: axis,
            spin: s.range((1.2, 3.5)) * if s.next() < 0.5 { -1.0 } else { 1.0 },
            drift: s.range(DRIFT),
            base: Vec3::ZERO,
        };
        commands.spawn((
            leaf,
            Mesh3d(sizes[i % sizes.len()].clone()),
            MeshMaterial3d(mats[i % mats.len()].clone()),
            Transform::default(),
            Visibility::Hidden,
            NotShadowCaster,
        ));
    }
    commands.insert_resource(s);
}

/// Сколько листопада в этой точке: 0 — нет, 1 — полный.
fn amount_at(p: Vec3) -> f32 {
    if p.y < crate::camp::mine::MINE_TOP {
        return 0.0;
    }
    ((terrain::amber_weight(p.x, p.z) - 0.3) / 0.5).clamp(0.0, 1.0)
}

/// Раз в полсекунды собирает клёны рядом с игроком.
fn find_trees(time: Res<Time>, player: Query<&Transform, With<Player>>, solids: Query<(&Solid, &GlobalTransform)>, mut trees: ResMut<Trees>) {
    trees.wait -= time.delta_secs();
    if trees.wait > 0.0 {
        return;
    }
    trees.wait = TREES_EVERY;
    trees.list.clear();
    let Ok(ptf) = player.single() else {
        return;
    };
    if amount_at(ptf.translation) <= 0.0 {
        return;
    }
    let at = ptf.translation.xz();
    for (s, tf) in &solids {
        let p = tf.translation();
        if s.kind != Kind::Palm || s.color != MAPLE_COLOR || p.xz().distance(at) > RADIUS {
            continue;
        }
        if let Body::Trunk { height, .. } = s.body {
            trees.list.push((p, height, 1.0 + height * 0.22));
        }
    }
}

/// Точка в кроне случайного клёна.
fn in_crown(s: &mut Leaves, trees: &Trees) -> Option<Vec3> {
    if trees.list.is_empty() {
        return None;
    }
    let (root, height, r) = trees.list[(s.next() * trees.list.len() as f32) as usize % trees.list.len()];
    let a = s.next() * std::f32::consts::TAU;
    let off = Vec2::from_angle(a) * r * s.next().sqrt();
    Some(root + Vec3::new(off.x, height * s.range(CROWN), off.y))
}

#[allow(clippy::too_many_arguments)]
fn fall(
    time: Res<Time>,
    wind: Res<Wind>,
    trees: Res<Trees>,
    player: Query<&Transform, (With<Player>, Without<Leaf>)>,
    mut s: ResMut<Leaves>,
    mut q: Query<(&mut Leaf, &mut Transform, &mut Visibility)>,
) {
    let Ok(ptf) = player.single() else {
        return;
    };
    let dt = time.delta_secs().min(0.1);
    let want = if trees.list.is_empty() { 0.0 } else { amount_at(ptf.translation) };
    s.fade += (want - s.fade).clamp(-FADE_SPEED * dt, FADE_SPEED * dt);
    if s.fade <= 0.0 {
        if s.shown {
            s.shown = false;
            for (_, _, mut v) in &mut q {
                v.set_if_neq(Visibility::Hidden);
            }
        }
        return;
    }
    let fresh = !s.shown;
    s.shown = true;
    let center = ptf.translation;
    let t = time.elapsed_secs();
    let n = LEAVES as f32;
    // Ветер порывами, как у травы и крон.
    let dir = wind.direction.normalize_or(Vec2::X);
    let gust = 0.6 + 0.4 * (t * 0.31).sin() + 0.2 * (t * 1.7).sin();
    for (i, (mut leaf, mut tf, mut vis)) in q.iter_mut().enumerate() {
        let push = dir * leaf.drift * wind.strength * gust;
        let step = Vec3::new(push.x, -leaf.fall, push.y) * dt;
        leaf.base += step;
        let off = leaf.base.xz() - center.xz();
        let ground = terrain::surface_y(leaf.base.x, leaf.base.z);
        if fresh || leaf.base.y < ground || off.length() > FAR {
            let Some(mut p) = in_crown(&mut s, &trees) else {
                vis.set_if_neq(Visibility::Hidden);
                continue;
            };
            // Сначала листья уже в пути: будто листопад шёл и до прихода игрока.
            if fresh {
                let k = s.next() * (p.y - terrain::surface_y(p.x, p.z)).max(0.0) / leaf.fall;
                p += Vec3::new(push.x, -leaf.fall, push.y) * k;
            }
            leaf.base = p;
        }
        let w = t * leaf.freq + leaf.phase;
        // Качание маятником: в стороны и чуть вверх на краях.
        let swing = Vec3::new(w.sin() * leaf.sway, (w * 2.0).cos().abs() * 0.08, (w * 0.7).cos() * leaf.sway * 0.5);
        tf.translation = leaf.base + swing;
        tf.rotation = Quat::from_axis_angle(leaf.spin_axis, t * leaf.spin + leaf.phase) * Quat::from_rotation_z(w.sin() * 0.6);
        let on = (i as f32 + 0.5) / n < s.fade;
        vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    }
}
