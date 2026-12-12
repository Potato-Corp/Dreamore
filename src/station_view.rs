//! Мини-катсцена у терминалов (Облучатель, торговый автомат), как у мобильного сборщика в
//! Subnautica: E — камера плавно подходит к экрану и заглядывает в него, потом открывается
//! терминал. Закрыл — камера возвращается. Руки на это время прячутся.
//!
//! Камера игрока — дочка тела, её позу каждый кадр пишет `player::camera_feel`; здесь поверх
//! неё смешивается поза «у экрана» (после `death_system::CameraOffsets`).

use crate::craft::Placed;
use crate::inventory::{Inventory, InventoryUi, Item};
use crate::player::{Player, PlayerCamera};
use bevy::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// Подход к экрану и возврат, секунды.
const IN_SECS: f32 = 0.65;
const OUT_SECS: f32 = 0.4;

static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Идёт катсцена или открыт терминал: руки не видны.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

#[derive(Resource, Default)]
pub struct StationView {
    target: Option<Entity>,
    /// 0 — камера у игрока, 1 — у экрана.
    t: f32,
    opened: bool,
    leaving: bool,
}

impl StationView {
    /// E по терминалу: начать подход (окно откроется в конце).
    pub fn begin(&mut self, e: Entity) {
        *self = StationView { target: Some(e), ..default() };
    }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Поза камеры «смотрю в экран» в мире.
fn screen_pose(gt: &GlobalTransform) -> Transform {
    let (c, n) = crate::cabinet::screen();
    let a = gt.affine();
    let c = a.transform_point3(c);
    let n = a.transform_vector3(n).normalize_or(Vec3::Z);
    // На таком расстоянии экран с рамкой заполняет почти весь кадр.
    let half_fov = (crate::player::FOV_DEGREES * 0.5).to_radians();
    let dist = (crate::cabinet::SCREEN_HALF.y + 0.05) / half_fov.tan();
    Transform::from_translation(c + n * dist).looking_at(c, Vec3::Y)
}

#[allow(clippy::too_many_arguments)]
fn drive(
    time: Res<Time>,
    mut view: ResMut<StationView>,
    mut books: ResMut<crate::books::Books>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<Inventory>,
    placed: Query<(&Placed, &GlobalTransform)>,
    player: Query<&Transform, (With<Player>, Without<PlayerCamera>)>,
    mut cam: Query<&mut Transform, With<PlayerCamera>>,
) {
    let dt = time.delta_secs().min(1.0 / 20.0);
    let Some(e) = view.target else {
        ACTIVE.store(false, Ordering::Relaxed);
        return;
    };
    let Ok((p, gt)) = placed.get(e) else {
        *view = StationView::default();
        ACTIVE.store(false, Ordering::Relaxed);
        return;
    };
    ACTIVE.store(true, Ordering::Relaxed);
    if view.leaving {
        view.t -= dt / OUT_SECS;
        if view.t <= 0.0 {
            *view = StationView::default();
            return;
        }
    } else if !view.opened {
        view.t = (view.t + dt / IN_SECS).min(1.0);
        if view.t >= 1.0 {
            view.opened = true;
            books.station = false;
            books.page = None;
            books.close_overlay();
            match p.item {
                Item::Irradiator => books.irr = Some(e),
                _ => books.shop = Some(e),
            }
            crate::inventory::set_open(&mut ui, &mut inv, true);
        }
    } else {
        // Таблица, открытая из терминала Облучателя, — камера остаётся у экрана.
        let shown = books.irr == Some(e) || books.shop == Some(e) || books.table_from_irr == Some(e);
        if !ui.open || !shown {
            view.leaving = true;
        }
    }
    let (Ok(ptf), Ok(mut ctf)) = (player.single(), cam.single_mut()) else { return };
    let world = screen_pose(gt);
    let inv_rot = ptf.rotation.inverse();
    let local_pos = inv_rot * (world.translation - ptf.translation);
    let local_rot = inv_rot * world.rotation;
    let k = ease(view.t);
    ctf.translation = ctf.translation.lerp(local_pos, k);
    ctf.rotation = ctf.rotation.slerp(local_rot, k);
}

/// `/lookin` — подойти к ближайшему терминалу (проверка катсцены без клавиши E).
fn commands_in(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut view: ResMut<StationView>,
    placed: Query<(Entity, &Placed, &GlobalTransform)>,
    player: Query<&Transform, With<Player>>,
) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        if c.trim() != "lookin" {
            continue;
        }
        let me = player.single().map(|t| t.translation).unwrap_or_default();
        let near = placed
            .iter()
            .filter(|(_, p, _)| matches!(p.item, Item::Irradiator | Item::TradingMachine))
            .min_by(|a, b| a.2.translation().distance(me).total_cmp(&b.2.translation().distance(me)));
        if let Some((e, _, gt)) = near {
            info!("lookin: терминал {:?}, игрок {:?}, поза экрана {:?}", gt.translation(), me, screen_pose(gt).translation);
            view.begin(e);
        }
    }
}

pub struct StationViewPlugin;

impl Plugin for StationViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StationView>()
            .add_systems(Update, commands_in)
            .add_systems(Update, drive.run_if(crate::menu::playing).after(crate::death_system::CameraOffsets).after(crate::effects::nausea_sway));
    }
}
