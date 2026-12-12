//! Спуск и подъём (просьбы 2026-12-05).
//!
//! Спуск — катсцена у люка главного корпуса: E по люку → игрок стоит на месте, круглая
//! ручка-штурвал медленно поворачивается, из-под люка идёт пар, экран медленно темнеет;
//! в темноте игрок переносится вниз, экран светлеет уже в лифтовой (`teleport`).
//! Штурвал — отдельная вещь у каждого люка (из меша корпуса убран, `structures/hq.rs`).
//!
//! Подъём — постоять в клети лифта в лифтовой `LIFT_WAIT` секунд: экран темнеет, игрок
//! наверху у люка. Пульт лифта (E) тоже работает, как раньше.

use super::{SectorState, anchor, arrival, exit_point, inside, teleport};
use crate::inventory::Notice;
use crate::player::Player;
use crate::structures::geo::Geo;
use crate::structures::hq;
use crate::structures::props::SleepFade;
use crate::structures::sites::{self, Kind};
use bevy::prelude::*;
use std::f32::consts::TAU;

/// Катсцена спуска, секунды: штурвал крутится до `TURN_END`, экран темнеет с `DARK_FROM`
/// до `DARK_TO`, в `TOTAL` игрок внизу.
const TURN_END: f32 = 2.8;
const DARK_FROM: f32 = 0.8;
const DARK_TO: f32 = 3.6;
const TOTAL: f32 = 3.9;
/// Сколько оборотов делает штурвал.
const TURNS: f32 = 1.25;
/// Сколько стоять в клети до подъёма и с какого момента темнеет.
const LIFT_WAIT: f32 = 3.0;
const LIFT_DARK: f32 = 1.2;
/// Клеть лифта в осях сектора (центр тела игрока должен быть внутри).
const CAGE_LO: Vec2 = Vec2::new(-1.0, 30.7);
const CAGE_HI: Vec2 = Vec2::new(1.0, 31.75);

pub struct RidePlugin;

impl Plugin for RidePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Descent>().add_systems(Update, (wheels, descend, steam, lift.run_if(crate::menu::playing)).chain());
    }
}

/// Идёт спуск: время с начала, где держать игрока, какой люк.
#[derive(Resource, Default)]
pub struct Descent {
    pub t: Option<f32>,
    hold: Vec3,
    hatch: Vec3,
    puff_clock: f32,
}

impl Descent {
    /// Из-под люка идёт пар (для звука).
    pub fn steaming(&self) -> bool {
        self.t.is_some_and(|t| (0.4..DARK_TO).contains(&t))
    }

    pub fn start(&mut self, hold: Vec3, hatch: Vec3) {
        *self = Descent { t: Some(0.0), hold, hatch, puff_clock: 0.0 };
    }
}

/// Штурвал люка: середина люка, поворот корпуса.
#[derive(Component)]
struct Wheel {
    at: Vec3,
    rot: Quat,
}

/// Клуб пара: плоская картинка дыма, всегда лицом к камере, крутится, растёт и тает.
#[derive(Component)]
struct Puff {
    vel: Vec3,
    age: f32,
    life: f32,
    size: f32,
    spin: f32,
    turn: f32,
    alpha: f32,
}

/// Сколько разных картинок дыма.
pub(crate) const SMOKE_KINDS: usize = 4;
/// Сторона картинки дыма, пиксели.
const SMOKE_PX: u32 = 64;

fn hash2(x: i32, y: i32, s: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263) ^ s.wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    (h ^ (h >> 16)) as f32 / u32::MAX as f32
}

/// Гладкий шум со швом по краю клетки `period` (чтобы облако было без резких границ).
fn value_noise(x: f32, y: f32, s: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (smooth(x - xi as f32), smooth(y - yi as f32));
    let a = hash2(xi, yi, s);
    let b = hash2(xi + 1, yi, s);
    let c = hash2(xi, yi + 1, s);
    let d = hash2(xi + 1, yi + 1, s);
    (a + (b - a) * fx) * (1.0 - fy) + (c + (d - c) * fx) * fy
}

/// Картинка клуба дыма: белые клубящиеся комки (несколько октав шума), мягкий неровный край.
pub(crate) fn smoke_image(variant: u32) -> Image {
    let n = SMOKE_PX;
    let mut data = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let u = (x as f32 + 0.5) / n as f32 * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / n as f32 * 2.0 - 1.0;
            let mut f = 0.0;
            let mut amp = 0.5;
            let mut freq = 3.0;
            for o in 0..5 {
                f += amp * value_noise(u * freq + 7.3, v * freq + 1.9, variant * 31 + o);
                amp *= 0.5;
                freq *= 2.0;
            }
            // Неровный край: радиус «съедается» шумом, получаются комки, а не круг.
            let r = (u * u + v * v).sqrt() + (f - 0.5) * 0.7;
            let edge = 1.0 - smooth((r - 0.25) / 0.6);
            let a = (edge * (0.35 + 0.9 * f)).clamp(0.0, 1.0);
            // Светлее в комках, в «впадинах» чуть серее.
            let l = 0.78 + 0.22 * f;
            data.extend_from_slice(&[(l * 255.0) as u8, (l * 255.0) as u8, ((l + 0.02).min(1.0) * 255.0) as u8, (a * 255.0) as u8]);
        }
    }
    Image::new(
        bevy::render::render_resource::Extent3d { width: n, height: n, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::default(),
    )
}

/// Модель штурвала: обод, четыре спицы, ступица (ось — y, середина на высоте люка).
fn wheel_mesh() -> Mesh {
    let mut g = Geo::default();
    g.kind = Some(6);
    let dark = [0.22, 0.23, 0.25];
    g.lathe(Vec3::Y * 0.05, &[(0.38, 0.0), (0.42, 0.04), (0.42, 0.1), (0.38, 0.12), (0.34, 0.08)], 24, |_| dark);
    for k in 0..4 {
        let a = k as f32 / 4.0 * TAU;
        g.tube(Vec3::Y * 0.1, Vec3::new(a.cos() * 0.4, 0.1, a.sin() * 0.4), 0.025, 0.025, 6, dark, None);
    }
    g.lathe(Vec3::Y * 0.05, &[(0.0, 0.0), (0.07, 0.0), (0.08, 0.05), (0.06, 0.1), (0.0, 0.11)], 12, |_| [0.40, 0.42, 0.44]);
    // Рукоять на ободе — видно, что штурвал поворачивается.
    g.tube(Vec3::new(0.4, 0.1, 0.0), Vec3::new(0.4, 0.26, 0.0), 0.03, 0.025, 8, [0.70, 0.58, 0.20], None);
    g.build()
}

/// Ставит штурвалы у ближних люков, крутит штурвал люка, в который спускаются.
#[allow(clippy::too_many_arguments)]
fn wheels(
    mut commands: Commands,
    descent: Res<Descent>,
    player: Query<&Transform, (With<Player>, Without<Wheel>)>,
    mut q: Query<(Entity, &Wheel, &mut Transform)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<crate::structures::StructureMat>>,
    mut cache: Local<Option<(Handle<Mesh>, Handle<crate::structures::StructureMat>)>>,
) {
    let Ok(ptf) = player.single() else { return };
    let me = ptf.translation;
    let wanted: Vec<(Vec3, Quat)> = sites::all()
        .into_iter()
        .filter(|s| s.kind == Kind::Hq)
        .map(|s| (s.origin() + s.rot() * hq::HATCH, s.rot()))
        .filter(|(p, _)| p.distance(me) < 200.0)
        .collect();
    for (e, w, mut tf) in &mut q {
        if !wanted.iter().any(|(p, _)| p.distance(w.at) < 0.01) {
            commands.entity(e).despawn();
            continue;
        }
        let turn = match descent.t {
            Some(t) if w.at.distance(descent.hatch) < 0.01 => {
                let k = (t / TURN_END).clamp(0.0, 1.0);
                // Медленно: трогается с усилием, потом идёт ровнее.
                k * k * (3.0 - 2.0 * k) * TURNS * TAU
            }
            _ => 0.0,
        };
        let r = w.rot * Quat::from_rotation_y(-turn);
        if tf.rotation != r {
            tf.rotation = r;
        }
    }
    let missing: Vec<(Vec3, Quat)> = wanted.into_iter().filter(|(p, _)| !q.iter().any(|(_, w, _)| w.at.distance(*p) < 0.01)).collect();
    if missing.is_empty() {
        return;
    }
    let (mesh, mat) = cache.get_or_insert_with(|| (meshes.add(wheel_mesh()), crate::structures::new_material(&mut mats))).clone();
    for (at, rot) in missing {
        commands.spawn((Wheel { at, rot }, Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), Transform::from_translation(at).with_rotation(rot)));
    }
}

/// Прозрачность затемнения → значение `SleepFade` (там a = (f / 1.6)^0.6).
fn veil(a: f32) -> f32 {
    1.6 * a.clamp(0.0, 1.0).powf(1.0 / 0.6)
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Ход катсцены спуска: держит игрока, ведёт затемнение, в конце — вниз.
fn descend(
    time: Res<Time>,
    mut descent: ResMut<Descent>,
    mut st: ResMut<SectorState>,
    mut player: Query<(&mut Player, &mut Transform)>,
    mut fade: ResMut<SleepFade>,
    mut notice: ResMut<Notice>,
) {
    let Some(t) = descent.t else { return };
    let Ok((mut p, mut tf)) = player.single_mut() else { return };
    let t = t + time.delta_secs();
    if t >= TOTAL {
        descent.t = None;
        let (at, yaw) = arrival();
        teleport(&mut p, &mut tf, at, yaw, &mut fade);
        st.visited = true;
        notice.0 = Some("Технический сектор Velora".into());
        return;
    }
    descent.t = Some(t);
    tf.translation = descent.hold;
    p.reset_motion();
    fade.0 = fade.0.max(veil(smooth((t - DARK_FROM) / (DARK_TO - DARK_FROM))));
}

/// Пар из-под люка во время спуска: клубы дыма растут, поднимаются, крутятся и тают.
#[allow(clippy::too_many_arguments)]
fn steam(
    mut commands: Commands,
    time: Res<Time>,
    mut descent: ResMut<Descent>,
    camera: Query<&GlobalTransform, With<crate::player::PlayerCamera>>,
    mut q: Query<(Entity, &mut Puff, &mut Transform, &MeshMaterial3d<StandardMaterial>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut cache: Local<Option<(Handle<Mesh>, Vec<Handle<Image>>)>>,
    mut seed: Local<u32>,
) {
    let dt = time.delta_secs();
    let cam = camera.single().map(|c| c.translation()).ok();
    for (e, mut pf, mut tf, mat) in &mut q {
        pf.age += dt;
        if pf.age >= pf.life {
            mats.remove(&mat.0);
            commands.entity(e).despawn();
            continue;
        }
        let k = pf.age / pf.life;
        pf.vel *= 1.0 - 1.2 * dt;
        tf.translation += pf.vel * dt;
        pf.turn += pf.spin * dt;
        // Быстро раздувается, потом медленно растёт дальше и тает.
        let s = pf.size * (0.4 + 0.9 * smooth(k * 2.0) + 0.5 * k);
        tf.scale = Vec3::splat(s);
        if let Some(c) = cam {
            let to = (c - tf.translation).normalize_or(Vec3::Z);
            tf.rotation = Transform::IDENTITY.looking_to(-to, Vec3::Y).rotation * Quat::from_rotation_z(pf.turn);
        }
        if let Some(mut m) = mats.get_mut(&mat.0) {
            let a = pf.alpha * smooth(k * 6.0) * (1.0 - smooth((k - 0.35) / 0.65));
            m.base_color = Color::srgba(0.9, 0.92, 0.93, a);
        }
    }
    let Some(t) = descent.t else { return };
    if !(0.4..DARK_TO).contains(&t) {
        return;
    }
    let (mesh, imgs) = cache
        .get_or_insert_with(|| (meshes.add(Rectangle::new(1.0, 1.0)), (0..SMOKE_KINDS as u32).map(|v| images.add(smoke_image(v))).collect()))
        .clone();
    descent.puff_clock += dt;
    // Пар усиливается, пока крутится штурвал.
    let every = if t < 1.4 { 0.09 } else { 0.045 };
    let mut rnd = || {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 8) as f32 / (1u32 << 24) as f32
    };
    while descent.puff_clock > every {
        descent.puff_clock -= every;
        let a = rnd() * TAU;
        let dir = Vec3::new(a.cos(), 0.0, a.sin());
        let at = descent.hatch + dir * 0.9 + Vec3::Y * 0.1;
        let vel = dir * (0.2 + rnd() * 0.35) + Vec3::Y * (0.5 + rnd() * 0.6);
        let img = imgs[(rnd() * SMOKE_KINDS as f32) as usize % SMOKE_KINDS].clone();
        let mat = mats.add(StandardMaterial {
            base_color: Color::srgba(0.9, 0.92, 0.93, 0.0),
            base_color_texture: Some(img),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            double_sided: true,
            cull_mode: None,
            ..default()
        });
        commands.spawn((
            Puff {
                vel,
                age: 0.0,
                life: 1.6 + rnd() * 1.0,
                size: 0.55 + rnd() * 0.4,
                spin: (rnd() - 0.5) * 1.2,
                turn: rnd() * TAU,
                alpha: 0.45 + rnd() * 0.25,
            },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(mat),
            Transform::from_translation(at).with_scale(Vec3::splat(0.05)),
            bevy::light::NotShadowCaster,
        ));
    }
}

/// Постоять в клети лифта — подъём наверх.
#[allow(clippy::too_many_arguments)]
fn lift(
    time: Res<Time>,
    st: Res<SectorState>,
    descent: Res<Descent>,
    rules: Res<crate::rules::Rules>,
    mut player: Query<(&mut Player, &mut Transform)>,
    mut fade: ResMut<SleepFade>,
    mut wait: Local<f32>,
) {
    let Ok((mut p, mut tf)) = player.single_mut() else { return };
    let me = tf.translation;
    let local = me - anchor();
    let in_cage = inside(me)
        && descent.t.is_none()
        && rules.mode != crate::rules::Mode::Spectator
        && local.x > CAGE_LO.x
        && local.x < CAGE_HI.x
        && local.z > CAGE_LO.y
        && local.z < CAGE_HI.y
        && local.y < 1.0;
    if !in_cage {
        *wait = 0.0;
        return;
    }
    *wait += time.delta_secs();
    if *wait >= LIFT_WAIT {
        *wait = 0.0;
        let (at, yaw) = exit_point(&st);
        teleport(&mut p, &mut tf, at, yaw, &mut fade);
        return;
    }
    fade.0 = fade.0.max(veil(smooth((*wait - LIFT_DARK) / (LIFT_WAIT - LIFT_DARK))));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sector::layout;

    /// Затемнение достигает полной черноты к концу и не бывает больше её.
    #[test]
    fn veil_matches_sleep_fade() {
        for a in [0.0f32, 0.3, 0.7, 1.0] {
            let f = veil(a);
            assert!(((f / 1.6).clamp(0.0, 1.0).powf(0.6) - a).abs() < 1e-4);
        }
        assert!(TURN_END < DARK_TO && DARK_TO < TOTAL && LIFT_DARK < LIFT_WAIT);
    }

    /// Клеть лифта стоит внутри лифтовой, точка прибытия — вне клети (иначе сразу наверх).
    #[test]
    fn cage_is_inside_lobby_and_not_at_arrival() {
        let r = layout::ROOMS[layout::LOBBY];
        assert!(CAGE_LO.cmpge(r.lo).all() && CAGE_HI.cmple(r.hi).all());
        let a = layout::ARRIVE.xz();
        assert!(!(a.cmpgt(CAGE_LO).all() && a.cmplt(CAGE_HI).all()));
    }
}
