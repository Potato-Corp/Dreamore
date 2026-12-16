//! Мёртвая зона: где она, вошёл ли игрок (с запасом, чтобы не мигало), атмосфера (ветер с песком,
//! без птиц) и отладочный телепорт в Дюны.

use super::DunesAudio;
use super::DunesFlags;
use super::kevin::tuning as k;
use crate::menu::Screen;
use crate::player::Player;
use crate::world::terrain;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

/// Насколько точка за границей Дюн, м (меньше нуля — ещё до неё). Граница — где вес Дюн 0,5.
pub fn depth(x: f32, z: f32) -> f32 {
    terrain::edge_dist(x, z) - (terrain::DUNES_FROM + terrain::DUNES_BLEND * 0.5)
}

/// Внутри ли зоны после этого кадра: войти — на `ZONE_HYSTERESIS` дальше границы, выйти — на столько же ближе.
pub fn next_inside(inside: bool, depth: f32) -> bool {
    if inside { depth > -k::ZONE_HYSTERESIS } else { depth > k::ZONE_HYSTERESIS }
}

/// Мёртвая зона глазами игрока.
#[derive(Resource, Default, Debug, Clone)]
pub struct DeadZone {
    pub inside: bool,
    /// Атмосфера зоны 0..1 (за `ZONE_FADE_SECS`).
    pub fade: f32,
    /// Последнее `depth` игрока.
    pub depth: f32,
}

impl DeadZone {
    /// Можно ли пускать птиц и прочую фауну.
    pub fn fauna_allowed(&self) -> bool {
        !self.inside && self.fade < 0.01
    }
}

/// Зона пересчитана (после неё баннеры и вибрация).
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ZoneSystems;

/// Игрок вошёл в зону (`entered`) или вышел из неё.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoneCrossed {
    pub entered: bool,
}

#[allow(clippy::too_many_arguments)]
fn track(
    time: Res<Time>,
    screen: Res<Screen>,
    player: Query<&Transform, With<Player>>,
    mut zone: ResMut<DeadZone>,
    mut flags: ResMut<DunesFlags>,
    mut audio: ResMut<DunesAudio>,
    mut crossed: MessageWriter<ZoneCrossed>,
    mut tint: ResMut<crate::sky::SkyTint>,
) {
    if *screen != Screen::Playing {
        // В меню и после выхода из мира небо обычное.
        if *screen == Screen::Main && tint.amount != 0.0 {
            tint.amount = 0.0;
        }
        return;
    }
    let Ok(tf) = player.single() else {
        return;
    };
    let p = tf.translation;
    let d = depth(p.x, p.z);
    let inside = next_inside(zone.inside, d);
    if inside != zone.inside {
        crossed.write(ZoneCrossed { entered: inside });
        if inside && !flags.visited {
            flags.visited = true;
        }
    }
    let target = if inside { 1.0 } else { 0.0 };
    let step = time.delta_secs() / k::ZONE_FADE_SECS;
    let fade = if zone.fade < target { (zone.fade + step).min(target) } else { (zone.fade - step).max(target) };
    if zone.inside != inside || zone.fade != fade || (zone.depth - d).abs() > 0.05 {
        *zone = DeadZone { inside, fade, depth: d };
    }
    if audio.wind != fade {
        audio.wind = fade;
    }
    let amount = fade * k::SKY_AMOUNT;
    if tint.amount != amount {
        *tint = crate::sky::SkyTint { amount, top: k::SKY_TOP, horizon: k::SKY_HORIZON };
    }
}

// ---------- Песчинки ветра ----------

#[derive(Component)]
struct Speck {
    /// Высота над песком и своя скорость.
    lift: f32,
    speed: f32,
    /// Длинная полоса песка (летит быстрее, повёрнута по ветру).
    streak: bool,
}

#[derive(Resource)]
struct Specks {
    rng: u32,
    shown: bool,
}

impl Specks {
    fn next(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }
}

fn spawn_specks(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let mesh = meshes.add(Cuboid::from_length(k::SPECK_SIZE));
    let mat = mats.add(StandardMaterial { base_color: Color::srgb(0.90, 0.80, 0.60), unlit: true, alpha_mode: AlphaMode::Blend, ..default() });
    let mut s = Specks { rng: 0x9e37_79b9, shown: false };
    for _ in 0..k::SPECKS {
        let lift = k::SPECK_HEIGHT.0 + s.next().powf(2.0) * (k::SPECK_HEIGHT.1 - k::SPECK_HEIGHT.0);
        let speed = k::WIND_SPEED.0 + s.next() * (k::WIND_SPEED.1 - k::WIND_SPEED.0);
        commands.spawn((Speck { lift, speed, streak: false }, Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), Transform::default(), Visibility::Hidden, NotShadowCaster));
    }
    let pale = mats.add(StandardMaterial { base_color: Color::srgba(0.93, 0.86, 0.68, 0.55), unlit: true, alpha_mode: AlphaMode::Blend, ..default() });
    let dir = Vec2::new(k::WIND_DIR.0, k::WIND_DIR.1).normalize();
    let yaw = Quat::from_rotation_y(-dir.y.atan2(dir.x));
    for _ in 0..k::STREAKS {
        let len = k::STREAK_LEN.0 + s.next() * (k::STREAK_LEN.1 - k::STREAK_LEN.0);
        let mesh = meshes.add(Cuboid::new(len, k::SPECK_SIZE * 0.5, k::SPECK_SIZE * 0.5));
        let lift = k::STREAK_HEIGHT.0 + s.next().powf(2.5) * (k::STREAK_HEIGHT.1 - k::STREAK_HEIGHT.0);
        let speed = k::STREAK_SPEED.0 + s.next() * (k::STREAK_SPEED.1 - k::STREAK_SPEED.0);
        commands.spawn((
            Speck { lift, speed, streak: true },
            Mesh3d(mesh),
            MeshMaterial3d(pale.clone()),
            Transform::from_rotation(yaw),
            Visibility::Hidden,
            NotShadowCaster,
        ));
    }
    commands.insert_resource(s);
}

fn wind(
    time: Res<Time>,
    zone: Res<DeadZone>,
    player: Query<&Transform, (With<Player>, Without<Speck>)>,
    mut specks: ResMut<Specks>,
    mut q: Query<(&Speck, &mut Transform, &mut Visibility)>,
) {
    let Ok(ptf) = player.single() else {
        return;
    };
    if zone.fade <= 0.0 {
        if specks.shown {
            specks.shown = false;
            for (_, _, mut v) in &mut q {
                v.set_if_neq(Visibility::Hidden);
            }
        }
        return;
    }
    let dir = Vec2::new(k::WIND_DIR.0, k::WIND_DIR.1).normalize();
    let center = ptf.translation.xz();
    let dt = time.delta_secs();
    // Порывы: два медленных синуса, ветер то стихает, то налетает.
    let t = time.elapsed_secs();
    let gust = 1.0 + k::GUST * ((t * 0.71).sin() * 0.6 + (t * 0.23 + 1.3).sin() * 0.4);
    let fresh = !specks.shown;
    let indoors = crate::structures::collide::covered(ptf.translation + Vec3::Y * 1.5, 14.0);
    specks.shown = true;
    let n = q.iter().len().max(1) as f32;
    for (i, (s, mut tf, mut vis)) in q.iter_mut().enumerate() {
        let mut p = tf.translation.xz() + dir * s.speed * gust * dt;
        let off = p - center;
        // Улетела далеко (или только появились) — новая с наветренной стороны или где угодно в круге.
        if fresh || off.length() > k::SPECK_RADIUS {
            let a = specks.next() * std::f32::consts::TAU;
            let r = k::SPECK_RADIUS * if fresh { specks.next().sqrt() } else { 1.0 };
            let mut o = Vec2::from_angle(a) * r;
            if !fresh && o.dot(dir) > 0.0 {
                o = -o;
            }
            p = center + o;
        }
        // Лёгкое подпрыгивание над песком.
        let hop = if s.streak { (t * 3.0 + i as f32).sin() * 0.15 } else { (p.x * 0.7 + p.y * 0.4 + i as f32).sin() * 0.08 };
        tf.translation = Vec3::new(p.x, terrain::surface_y(p.x, p.y) + s.lift + hop, p.y);
        // Под крышей (главный корпус Velora и другие постройки) песок не летает; игрок внутри — нигде.
        let on = (i as f32 + 0.5) / n < zone.fade && depth(p.x, p.y) > 0.0 && !indoors && !crate::structures::collide::covered(tf.translation, 14.0);
        vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    }
}

// ---------- Отладка ----------

/// Точка на песке глубоко в Дюнах в сторону, куда смотрит игрок от центра мира (или по +x).
pub fn dunes_point(from: Vec3) -> Vec3 {
    let dir = if from.xz().length() > 50.0 { from.xz().normalize() } else { Vec2::X };
    let half = crate::world::world_half_size();
    let mut r = terrain::DUNES_FROM;
    let mut best = None;
    while r < half - 40.0 {
        let p = dir * r;
        if depth(p.x, p.y) > 120.0 && terrain::ground_at(p.x, p.y) == terrain::Ground::Sand && terrain::mountain_weight(p.x, p.y) <= 0.0 {
            best = Some(p);
            break;
        }
        r += 4.0;
    }
    let p = best.unwrap_or(dir * (half - 120.0));
    Vec3::new(p.x, terrain::surface_y(p.x, p.y) + 0.5, p.y)
}

#[cfg(debug_assertions)]
fn debug_teleport(
    keys: Res<ButtonInput<KeyCode>>,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut player: Query<(&mut Player, &mut Transform)>,
) {
    let alt = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
    let chat = cmds.read().any(|c| c.0.trim() == "dunes");
    if !(chat || (alt && keys.just_pressed(KeyCode::Digit1))) {
        return;
    }
    let Ok((mut p, mut tf)) = player.single_mut() else {
        return;
    };
    let to = dunes_point(tf.translation);
    info!("Дюны: телепорт в {:.0} {:.0} {:.0}", to.x, to.y, to.z);
    tf.translation = to;
    p.velocity = Vec3::ZERO;
}

pub fn plugin(app: &mut App) {
    app.init_resource::<DeadZone>()
        .add_message::<ZoneCrossed>()
        .add_systems(Startup, spawn_specks)
        .add_systems(Update, (track, wind.run_if(crate::menu::in_world)).chain().in_set(ZoneSystems));
    #[cfg(debug_assertions)]
    app.add_systems(Update, debug_teleport.before(track));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hysteresis_never_flickers_at_the_border() {
        // Игрок топчется у самой границы: зона не переключается.
        let mut inside = false;
        let mut flips = 0;
        for i in 0..2000 {
            let d = (i as f32 * 0.37).sin() * (k::ZONE_HYSTERESIS - 0.5);
            let next = next_inside(inside, d);
            flips += (next != inside) as u32;
            inside = next;
        }
        assert_eq!(flips, 0);
        // Прошёл на 8 м дальше — внутри; вернулся к самой границе — всё ещё внутри; отошёл на 8 м — снаружи.
        assert!(!next_inside(false, k::ZONE_HYSTERESIS - 0.01));
        assert!(next_inside(false, k::ZONE_HYSTERESIS + 0.01));
        assert!(next_inside(true, 0.0));
        assert!(next_inside(true, -k::ZONE_HYSTERESIS + 0.01));
        assert!(!next_inside(true, -k::ZONE_HYSTERESIS - 0.01));
    }

    #[test]
    fn zone_is_the_dunes_biome() {
        // Граница — там, где биом сменяется на Дюны.
        let half = crate::world::world_half_size();
        let mut r = 1500.0;
        while r < half {
            let inside_deep = depth(r, 0.0) > 1.0;
            if inside_deep {
                assert_eq!(terrain::biome_at(r, 0.0), terrain::Biome::Dunes, "r {r}");
            }
            if depth(r, 0.0) < -1.0 {
                assert_eq!(terrain::biome_at(r, 0.0), terrain::Biome::Dream, "r {r}");
            }
            r += 7.0;
        }
        // Центр мира и лагерь — не зона.
        assert!(depth(0.0, 0.0) < -1000.0);
    }

    /// Точка для снимков: `cargo test print_dunes_point -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn print_dunes_point() {
        let p = dunes_point(Vec3::ZERO);
        println!("дюны: {:.1},{:.1},{:.1}", p.x, p.y, p.z);
    }

    #[test]
    fn debug_point_is_on_sand_inside() {
        let p = dunes_point(Vec3::ZERO);
        assert!(depth(p.x, p.z) > k::ZONE_HYSTERESIS);
        assert_eq!(terrain::ground_at(p.x, p.z), terrain::Ground::Sand);
    }
}
