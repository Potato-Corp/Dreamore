//! Глубоко под землёй поверхность не видна: её не рисуем и солнце не считает тени.
//!
//! Причина просадки FPS в шахте (замер 2026-12-09, `scripts/perf.ps1` mine1..5, трасса `trace_chrome`):
//! камера в шахте смотрит сквозь скалу, отсечение по пирамиде видимости не знает про камень,
//! и на каждый кадр уходили ~10 тыс. объектов острова (рельеф, трава, пальмы, вода) плюс два
//! каскада теней солнца для них. Под землёй их всё равно не видно: это отсечение закрытого, а не
//! уменьшение дальности.
//!
//! Скрываются только объекты чанков (`ChunkOf`), у которых видимость по умолчанию; кого скрыли,
//! помечаем `SurfaceCulled` и возвращаем только их. Поверхность видна, если камера у ствола лифта,
//! лифт едет, или на первом этаже есть яма с поверхности (`mine::any_open`).

use bevy::light::DirectionalLight;
use bevy::prelude::*;

use super::ChunkOf;
use crate::camp::{layout, mine};
use crate::player::PlayerCamera;

/// Скрыт этим модулем (вернуть видимость при выходе наверх).
#[derive(Component)]
pub struct SurfaceCulled;

/// Сейчас поверхность скрыта.
#[derive(Resource, Default)]
pub struct Underground(pub bool);

/// Глубже этого под `MINE_TOP` поверхность точно закрыта скалой.
const MARGIN: f32 = 3.0;

/// Нужно ли скрывать поверхность при камере в `cam`.
pub fn hide_surface(cam: Vec3, ride: bool) -> bool {
    if crate::sector::inside(cam) || crate::structures::fort::sealed(cam) {
        return true;
    }
    if ride || cam.y > mine::MINE_TOP - MARGIN {
        return false;
    }
    // Из клети небо видно на любой глубине; с первого этажа — и у ствола, и через ямы с поверхности.
    if layout::in_shaft(cam.x, cam.z) {
        return false;
    }
    let first = cam.y > mine::level_y(1) + 2.0;
    !(first && (cam.xz().distance(layout::MINE) < layout::SHAFT_HALF + 1.0 || mine::any_open()))
}

pub fn cull_surface(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    ride: Option<Res<crate::camp::Ride>>,
    mut state: ResMut<Underground>,
    mut commands: Commands,
    mut fresh: Query<(Entity, &mut Visibility), (With<ChunkOf>, Without<SurfaceCulled>)>,
    mut culled: Query<(Entity, &mut Visibility), (With<ChunkOf>, With<SurfaceCulled>)>,
    mut sun: Query<&mut DirectionalLight, With<crate::sky::SkyLight>>,
) {
    let Ok(cam) = camera.single() else {
        return;
    };
    let hide = hide_surface(cam.translation(), ride.is_some_and(|r| r.active));
    if hide {
        // Новые чанки подгружаются и под землёй: прячем и их.
        for (e, mut v) in &mut fresh {
            if *v == Visibility::Inherited {
                *v = Visibility::Hidden;
                commands.entity(e).insert(SurfaceCulled);
            }
        }
    } else if state.0 {
        for (e, mut v) in &mut culled {
            v.set_if_neq(Visibility::Inherited);
            commands.entity(e).remove::<SurfaceCulled>();
        }
    }
    if state.0 != hide {
        state.0 = hide;
        for mut s in &mut sun {
            s.shadow_maps_enabled = !hide;
        }
    }
}
