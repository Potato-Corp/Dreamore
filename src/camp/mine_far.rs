//! Дальше тумана шахты ничего не рисуем (Update 6.2, этап 10).
//!
//! Туман шахты чёрный: у обычных материалов он кончается в 10–17 м (`underground::fog_range`), у пиксельного камня
//! и кристаллов свой, 25 м (`PixelSettings::fog_end`), но цветные
//! глыбы и кристаллы руды проступают сквозь темноту и дальше (снимок: золото с 37 м), это ориентир для игрока.
//! Поэтому граница — `ORE_SIGHT` (`sight`). Этаж больше
//! сотни метров: камень, руда, крепи и пламя факелов за ней всё равно рисовались и каждый кадр меняли меши. Прячем прямых
//! детей этажей (`FloorRoot`), которые целиком дальше конца тумана плюс запас (`LIGHT`: лампа за туманом может
//! доставать светом до видимого). Отдельные лампы пещер не трогаем: ими занят `underground::light_budget`. Картинка не меняется: там был ровный чёрный цвет.
//!
//! За камнем рисуется небо (купол и облака без тумана), поэтому вокруг камеры встаёт чёрная сфера `Shell`.
//! Серный пар (`sulfur::Vapor`) туман не берёт, его видно издалека: реки ближе `RIVER` остаются, и остаётся
//! скала в их сторону, иначе пар просвечивал бы сквозь неё. Искры кристаллов без тумана гаснут на 25 м, ближе спрятанного.
//! Когда туман не полный (лифт, ствол, поверхность), всё показывается. Кого спрятали, помечаем `FarCulled`
//! и возвращаем только их.

use super::underground::{FloorRoot, dark_full, fog_range};
use crate::pixel::PixelSettings;
use bevy::camera::primitives::Aabb;
use bevy::prelude::*;

/// Запас для факелов и крепей с факелом: их свет достаёт на 11 м (`underground::TORCH_RANGE`).
const LIGHT: f32 = 12.0;
/// Запас для камня и руды: у руды своя лампочка на 2,8 м.
const GLOW: f32 = 3.0;
/// Дальше этого серного пара не видно: ходы не бывают такими прямыми, м.
const RIVER: f32 = 60.0;
/// Радиус предметов без своей рамки (выступ руды, крепь с факелом), м.
const PIECE: f32 = 3.5;
/// Чтобы на границе не мигало: спрятанное возвращается чуть ближе, чем прячется, м.
const SLACK: f32 = 1.5;
/// Как часто проверять, с. За это время бегом проходят меньше `SLACK`.
const EVERY: f32 = 0.1;

#[derive(Component)]
pub struct FarCulled;

/// Чёрная сфера на камере: закрывает небо там, где скала спрятана.
#[derive(Component)]
pub struct Shell;

/// Радиус сферы, м: дальше искр кристаллов, которые видны сквозь туман.
const SHELL: f32 = 70.0;

pub fn spawn_shell(mut commands: Commands, camera: Query<Entity, Added<crate::player::PlayerCamera>>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    for cam in &camera {
        commands.spawn((
            Shell,
            ChildOf(cam),
            Mesh3d(meshes.add(Sphere::new(SHELL).mesh().uv(24, 12))),
            MeshMaterial3d(mats.add(StandardMaterial { base_color: Color::BLACK, unlit: true, fog_enabled: false, cull_mode: None, ..default() })),
            Transform::IDENTITY,
            Visibility::Hidden,
            bevy::light::NotShadowCaster,
            bevy::light::NotShadowReceiver,
        ));
    }
}

/// Докуда проступает руда: дальше она мельче пары пикселей, а такие прямые ходы редки, м.
const ORE_SIGHT: f32 = 45.0;

/// Докуда что-то видно на высоте `y`, м.
fn sight(y: f32, pixel: &PixelSettings) -> f32 {
    if pixel.fog { fog_range(y).1.max(pixel.fog_end).max(ORE_SIGHT) } else { f32::MAX }
}

/// Прятать ли предмет на расстоянии `d` (до ближнего края), когда видно до `end`, с запасом `spare`.
fn far(d: f32, end: f32, spare: f32, hidden: bool) -> bool {
    d > end + spare + if hidden { 0.0 } else { SLACK }
}

/// Может ли шар `p` радиуса `r` закрывать от глаз `eye` реку — шар `c` радиуса `cr`.
fn covers(eye: Vec3, (p, r): (Vec3, f32), (c, cr): (Vec3, f32)) -> bool {
    let (tp, tc) = (p - eye, c - eye);
    let (dp, dc) = (tp.length(), tc.length());
    if dp <= r || dc <= cr {
        return true;
    }
    if dp - r > dc + cr {
        return false;
    }
    tp.angle_between(tc) < (r / dp).asin() + (cr / dc).asin()
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn cull(
    mut commands: Commands,
    time: Res<Time>,
    mut last: Local<(f32, Vec3)>,
    camera: Query<&GlobalTransform, With<crate::player::PlayerCamera>>,
    floors: Query<(&Children, &InheritedVisibility), With<FloorRoot>>,
    mut pieces: Query<(&GlobalTransform, Option<&Aabb>, Has<Mesh3d>, Has<FarCulled>, Has<super::sulfur::Vapor>, &mut Visibility), (Without<PointLight>, Without<Shell>)>,
    hidden: Query<Entity, With<FarCulled>>,
    rivers: Query<(&GlobalTransform, &Aabb), With<super::sulfur::Vapor>>,
    (pixel, torches): (Res<PixelSettings>, Query<(), With<super::underground::WallTorch>>),
    surface: Res<crate::world::cull::Underground>,
    mut shell: Query<&mut Visibility, With<Shell>>,
) {
    let now = time.elapsed_secs();
    let Ok(cam) = camera.single() else { return };
    let at = cam.translation();
    // Перенос (команда, смерть, гость сети) проверяется сразу, иначе миг темноты.
    if now < last.0 && at.distance(last.1) < SLACK {
        return;
    }
    *last = (now + EVERY, at);
    // Пока видна поверхность (ствол, яма сверху), за туманом небо, а не чернота: прятать нельзя.
    let on = dark_full(at) && surface.0;
    for mut v in &mut shell {
        v.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    }
    if !on {
        for e in &hidden {
            if let Ok((.., mut v)) = pieces.get_mut(e) {
                v.set_if_neq(Visibility::Inherited);
            }
            commands.entity(e).remove::<FarCulled>();
        }
        return;
    }
    let end = sight(at.y, &pixel);
    let ball = |gt: &GlobalTransform, b: &Aabb| (gt.affine().transform_point3(b.center.into()), gt.radius_vec3a(b.half_extents));
    let shown: Vec<(Vec3, f32)> = rivers.iter().map(|(gt, b)| ball(gt, b)).filter(|(c, r)| c.distance(at) - r < RIVER).collect();
    for (kids, seen) in &floors {
        // Соседний этаж и так спрятан целиком.
        if !seen.get() {
            continue;
        }
        for &e in kids {
            let Ok((gt, aabb, mesh, was, vapor, mut v)) = pieces.get_mut(e) else { continue };
            let (c, r) = match aabb {
                Some(b) => ball(gt, b),
                // Меш без рамки: она появится к следующей проверке.
                None if mesh => continue,
                None => (gt.translation(), PIECE),
            };
            let spare = if mesh && !torches.contains(e) { GLOW } else { LIGHT };
            let d = c.distance(at) - r;
            let hide = if vapor { d > RIVER } else { far(d, end, spare, was) && !shown.iter().any(|s| covers(at, (c, r), *s)) };
            if hide && !was && *v == Visibility::Inherited {
                *v = Visibility::Hidden;
                commands.entity(e).insert(FarCulled);
            } else if !hide && was {
                v.set_if_neq(Visibility::Inherited);
                commands.entity(e).remove::<FarCulled>();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Видимое туманом не прячется ни на одном этаже, у границы нет мигания.
    #[test]
    fn nothing_inside_the_fog_is_hidden() {
        for f in 0..crate::camp::mine::FLOORS {
            let (start, end) = fog_range(crate::camp::mine::FLOOR_Y - f as f32 * crate::camp::mine::GAP);
            assert!(start < end, "этаж {f}: {start}..{end}");
            let see = sight(crate::camp::mine::FLOOR_Y - f as f32 * crate::camp::mine::GAP, &PixelSettings::default());
            assert!(see >= end && see >= PixelSettings::default().fog_end);
            for spare in [GLOW, LIGHT] {
                assert!(!far(see, see, spare, false) && !far(see + spare, see, spare, true));
                let edge = see + spare + SLACK * 0.5;
                assert!(!far(edge, see, spare, false) && far(edge, see, spare, true));
                assert!(far(see + spare + SLACK + 0.1, see, spare, false));
            }
        }
    }

    /// Скала между глазами и рекой остаётся, сбоку и за рекой — нет.
    #[test]
    fn rock_in_front_of_a_river_stays() {
        let river = (Vec3::new(0.0, 0.0, -50.0), 6.0);
        assert!(covers(Vec3::ZERO, (Vec3::new(1.0, 0.0, -35.0), 4.0), river));
        assert!(covers(Vec3::ZERO, (Vec3::new(5.0, 0.0, -30.0), 4.0), river));
        assert!(!covers(Vec3::ZERO, (Vec3::new(35.0, 0.0, -10.0), 4.0), river));
        assert!(!covers(Vec3::ZERO, (Vec3::new(0.0, 0.0, 35.0), 4.0), river));
        assert!(!covers(Vec3::ZERO, (Vec3::new(0.0, 0.0, -70.0), 4.0), river));
    }
}
