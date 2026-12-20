//! Лифт заброшенной шахты с лифтом (вариант 2, просьба пользователя 2026-12-04).
//!
//! Площадка ходит по стволу между этажами (`oldmine::level_floor`). Встал на площадку и нажал
//! E — едет на этаж ниже, с нижнего — наверх. Подошёл к стволу на другом этаже — площадка
//! сама приезжает за тобой. Высота площадки — `oldmine::lift_y` (по ней же `oldmine::ground`
//! даёт пол в стволе), модель — `structures::models::lift_cage`, ставит её `structures::sync`.

use super::oldmine::{self, level_floor};
use crate::player::{Player, ViewKick};
use bevy::prelude::*;

/// Скорость площадки, м/с.
const SPEED: f32 = 2.2;

/// Площадка в стволе шахты `0` (id постройки).
#[derive(Component)]
pub struct OldCage(pub u32);

/// Поездка площадки.
#[derive(Resource, Default)]
struct Trip {
    active: bool,
    id: u32,
    from: f32,
    to: f32,
    t: f32,
    secs: f32,
    /// Игрок едет на площадке.
    carry: bool,
    /// Уровень поверхности постройки (оси → мир по высоте).
    level: f32,
}

pub struct OldLiftPlugin;

impl Plugin for OldLiftPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Trip>().add_systems(
            Update,
            (call.after(crate::drops::Aiming), ride, cages).chain().before(crate::player::PlayerSystems::Move).run_if(crate::menu::playing),
        );
    }
}

fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// E на площадке — поехать; у ствола на другом этаже — позвать площадку.
fn call(
    keys: Res<ButtonInput<KeyCode>>,
    (chat, ui, interact): (Res<crate::chat::ChatState>, Res<crate::inventory::InventoryUi>, Res<crate::drops::Interact>),
    player: Query<&Transform, With<Player>>,
    mut trip: ResMut<Trip>,
    mut notice: ResMut<crate::inventory::Notice>,
    mut hinted: Local<Option<u32>>,
) {
    if trip.active {
        return;
    }
    let Ok(ptf) = player.single() else { return };
    let Some((site, l)) = oldmine::lift_near(ptf.translation, 3.4) else {
        *hinted = None;
        return;
    };
    let n = site.mine_floors();
    let plat = oldmine::lift_y(site.id);
    let here = (0..n).min_by(|a, b| (level_floor(*a) - l.y).abs().total_cmp(&(level_floor(*b) - l.y).abs())).unwrap_or(0);
    let on = oldmine::in_shaft(l) && (l.y - plat).abs() < 0.8;
    let start = |trip: &mut Trip, to: f32, carry: bool| {
        *trip = Trip { active: true, id: site.id, from: plat, to, t: 0.0, secs: (to - plat).abs() / SPEED + 1.2, carry, level: site.level };
    };
    if on {
        if *hinted != Some(site.id) {
            *hinted = Some(site.id);
            notice.0 = Some(format!("Лифт: этаж {} из {n}. E — {}", here + 1, if here + 1 < n { "вниз" } else { "наверх" }));
        }
        // E по предмету или сундуку под прицелом лифт не отправляет.
        if keys.just_pressed(KeyCode::KeyE) && !chat.open && !ui.open && interact.target.is_none() {
            let next = if here + 1 < n { here + 1 } else { 0 };
            start(&mut trip, level_floor(next), true);
        }
        return;
    }
    *hinted = None;
    // Рядом со стволом на этаже, где площадки нет: она едет сюда.
    if (l.y - level_floor(here)).abs() < 1.6 && (plat - level_floor(here)).abs() > 0.1 && (l.xz() - crate::structures::sites::LIFT_SHAFT).length() < 2.8 {
        start(&mut trip, level_floor(here), false);
        notice.0 = Some("Лифт едет за тобой".into());
    }
}

fn ride(time: Res<Time>, mut trip: ResMut<Trip>, mut kick: ResMut<ViewKick>, mut player: Query<&mut Transform, With<Player>>) {
    if !trip.active {
        return;
    }
    trip.t += time.delta_secs() / trip.secs.max(0.1);
    let t = trip.t.min(1.0);
    let y = trip.from + (trip.to - trip.from) * ease(t);
    oldmine::set_lift_y(trip.id, y);
    if trip.carry {
        match player.single_mut() {
            Ok(mut ptf) if oldmine::lift_near(ptf.translation, 3.4).is_some_and(|(s, l)| s.id == trip.id && oldmine::in_shaft(l)) => {
                ptf.translation.y = trip.level + y;
            }
            // Сошёл с площадки или перенесло командой — дальше едет пустая.
            _ => trip.carry = false,
        }
    }
    if trip.t >= 1.0 {
        trip.active = false;
        if trip.carry {
            kick.power = kick.power.max(0.3);
        }
    }
}

fn cages(mut q: Query<(&OldCage, &mut Transform)>) {
    for (c, mut tf) in &mut q {
        tf.translation.y = oldmine::lift_y(c.0);
    }
}
