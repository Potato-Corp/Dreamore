//! Видно, что делает другой игрок (этап V, docs/WORLD_SYNC.md): предмет в руке, взмах, шаги, пауза.
//!
//! Устройство:
//! - По сети — три поля `wire::Pose` (все с `serde(default)`): `held` — код предмета (`held_code`,
//!   хэш его id, 0 — пусто), `paused` — открыта пауза или настройки, `swing` — счётчик ударов по кругу
//!   (каждый `hands::Strike` и удар пустой рукой `building::breaking::Blow` +1). Своё заполняет `fill` из `my_pose`.
//! - Получатель (`avatar`): предмет — меш из `hands::models` в правой кисти фигуры, сменился счётчик —
//!   взмах `body::swing_arm`, шаги — `body::footfall` по фазе шага фигуры, звук `SfxId::Step` в точке
//!   фигуры (тише вдали, как все звуки мира). Лишних данных для шагов не нужно.
//! - Значок паузы — здесь (`pause_badges`): как значок «E» над предметом (`drops::prompt`, вид «над
//!   предметом»), только со стрелочкой (`death_system::pause_badge`), над головой фигуры.
//!
//! Для снимков с подставными фигурами (`DREAMORE_NET_DUMMIES`): `DREAMORE_NET_DUMMY_HELD=pickaxe,axe`
//! (id предметов по номерам фигур), `DREAMORE_NET_DUMMY_PAUSED=1`, `DREAMORE_NET_DUMMY_SWING=<сек>` (взмах
//! раз в столько секунд), `DREAMORE_NET_DUMMY_SWING_K=<0..1>` (взмах застыл на этой доле — в `avatar`).

use super::avatar::Avatar;
use super::wire::Pose;
use super::Peers;
use crate::inventory::{Inventory, Item};
use crate::menu::Screen;
use crate::player::PlayerCamera;
use bevy::prelude::*;
use std::collections::HashMap;
use std::sync::OnceLock;

pub struct VisiblePlugin;

impl Plugin for VisiblePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Swings>()
            .init_resource::<Hurts>()
            .add_systems(Update, (count_swings, count_hurts, pause_badges.after(super::tick)));
    }
}

/// Сколько раз этот игрок ударил (по кругу): уходит в `Pose::swing`.
#[derive(Resource, Default)]
struct Swings(u8);

/// Удар инструментом — `Strike`, удар пустой рукой — `Blow` без инструмента (у руки `Strike` нет,
/// и раньше другие игроки удара кулаком не видели).
fn count_swings(mut strikes: MessageReader<crate::hands::Strike>, mut blows: MessageReader<crate::building::breaking::Blow>, mut swings: ResMut<Swings>) {
    let n = strikes.read().count() + blows.read().filter(|b| b.tool.is_none()).count();
    swings.0 = swings.0.wrapping_add(n as u8);
}

/// Свои заметные удары (`Pose::hurt`): счётчик по кругу и здоровье в прошлом кадре.
#[derive(Resource, Default)]
struct Hurts {
    count: u8,
    last: Option<f32>,
}

/// Здоровье упало сразу на `HURT_MIN` и больше — удар (мелкий голод по капле фигуру не дёргает).
const HURT_MIN: f32 = 2.0;

fn count_hurts(vitals: Option<Res<crate::hud::Vitals>>, death: Option<Res<crate::death_system::DeathState>>, mut h: ResMut<Hurts>) {
    let Some(v) = vitals else { return };
    let alive = death.is_none_or(|d| d.alive());
    if let Some(last) = h.last
        && alive
        && last - v.health >= HURT_MIN
    {
        h.count = h.count.wrapping_add(1);
    }
    h.last = Some(v.health);
}

/// Код предмета для сети: FNV-1a от его id (id не меняются — на них стоят сохранения). 0 — пусто.
pub fn held_code(item: Option<Item>) -> u32 {
    let Some(item) = item else {
        return 0;
    };
    let h = item.id().bytes().fold(0x811c_9dc5u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    h.max(1)
}

/// Предмет по коду из сети. Неизвестный (другая версия игры) — `None`, рука пустая.
pub fn held_item(code: u32) -> Option<Item> {
    static TABLE: OnceLock<HashMap<u32, Item>> = OnceLock::new();
    if code == 0 {
        return None;
    }
    TABLE.get_or_init(|| Item::all().into_iter().map(|i| (held_code(Some(i)), i)).collect()).get(&code).copied()
}

/// Своё для `Pose`: предмет в руке, пауза (меню Esc или настройки поверх мира), счётчик ударов.
pub fn fill(world: &World, pose: &mut Pose) {
    pose.held = held_code(world.get_resource::<Inventory>().and_then(Inventory::held));
    pose.paused = world.get_resource::<Screen>().is_some_and(|s| matches!(s, Screen::Pause | Screen::Settings));
    pose.swing = world.get_resource::<Swings>().map_or(0, |s| s.0);
    pose.vib = world.get_resource::<crate::dunes::seismo::Vibration>().map_or(0.0, |v| v.value);
    pose.hurt = world.get_resource::<Hurts>().map_or(0, |h| h.count);
    // Мёртв — от смерти до возрождения; терминал создания мира смертью не считается.
    pose.dead = world.get_resource::<crate::death_system::DeathState>().is_some_and(|d| !d.alive() && !d.booting());
}

/// Подставным фигурам: (предмет, пауза, счётчик взмахов) по переменным из шапки.
pub fn dummy_extras(id: u32, now: f64) -> (u32, bool, u8) {
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    let held = var("DREAMORE_NET_DUMMY_HELD").map_or(0, |list| {
        let ids: Vec<&str> = list.split(',').map(str::trim).collect();
        held_code(Item::from_id(ids[(id as usize).saturating_sub(1) % ids.len()]))
    });
    let paused = var("DREAMORE_NET_DUMMY_PAUSED").is_some_and(|v| v != "0");
    let swing = var("DREAMORE_NET_DUMMY_SWING").and_then(|v| v.parse::<f64>().ok()).filter(|p| *p > 0.1).map_or(0, |p| (now / p) as u64 as u8);
    (held, paused, swing)
}

/// Значок паузы над фигурой.
#[derive(Component)]
struct PauseBadge(u32);

/// Непрозрачность — как у значка «E» (`drops::PROMPT_ALPHA`).
const BADGE_ALPHA: f32 = 0.85;
/// Остриё значка над ступнями фигуры, м (макушка около 1,85).
const BADGE_UP: f32 = 2.05;
/// Дальше значок не показывается, м.
const BADGE_RANGE: f32 = 60.0;

/// Над каждым игроком в паузе — значок со стрелочкой; вернулся в игру — значок пропал.
#[allow(clippy::too_many_arguments)]
fn pause_badges(
    mut commands: Commands,
    peers: Res<Peers>,
    screen: Res<Screen>,
    time: Res<Time<Real>>,
    mut image: Local<Option<Handle<Image>>>,
    mut images: ResMut<Assets<Image>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform), With<PlayerCamera>>,
    avatars: Query<(&Avatar, &GlobalTransform)>,
    mut badges: Query<(Entity, &PauseBadge, &mut Node, &mut Visibility)>,
) {
    let now = time.elapsed_secs_f64();
    // Остриё значка у каждой фигуры в паузе (на экране).
    let mut tips: HashMap<u32, Vec2> = HashMap::new();
    if let (Ok(window), Ok((cam, cam_tf)), Screen::Playing) = (window.single(), camera.single(), *screen) {
        for (a, tf) in &avatars {
            let Some(pose) = peers.list.get(&a.id).and_then(|p| p.pose(now)).filter(|p| p.paused) else {
                continue;
            };
            let top = tf.translation() + Vec3::Y * (BADGE_UP - super::body::CROUCH_DROP * pose.crouch);
            let dist = top.distance(cam_tf.translation());
            if dist > BADGE_RANGE {
                continue;
            }
            if let Some(mut p) = crate::inventory::ui::to_screen(window, cam, cam_tf, top) {
                // Над ником (`nameplate`), если он виден: значок не закрывает имя.
                if super::nameplate::alpha(dist) > 0.0 {
                    p.y -= super::nameplate::line_px(window.height());
                }
                tips.insert(a.id, p);
            }
        }
    }
    let Ok(window) = window.single() else {
        return;
    };
    let sf = window.scale_factor();
    let k = crate::death_system::key_badge_scale(window.physical_height() as f32) / sf;
    let (w, h) = crate::death_system::KEY_BADGE;
    let size = Vec2::new(w, h) * k;
    let mut placed: Vec<u32> = Vec::new();
    for (e, b, mut node, mut vis) in &mut badges {
        let Some(tip) = tips.get(&b.0) else {
            commands.entity(e).despawn();
            continue;
        };
        place(&mut node, *tip, size, sf);
        vis.set_if_neq(Visibility::Inherited);
        placed.push(b.0);
    }
    for (id, tip) in tips.into_iter().filter(|(id, _)| !placed.contains(id)) {
        let img = image.get_or_insert_with(|| images.add(crate::death_system::pause_badge())).clone();
        let mut node = Node { position_type: PositionType::Absolute, ..default() };
        place(&mut node, tip, size, sf);
        commands.spawn((
            PauseBadge(id),
            ImageNode { image: img, color: Color::WHITE.with_alpha(BADGE_ALPHA), ..default() },
            node,
            Visibility::Inherited,
            Pickable::IGNORE,
            GlobalZIndex(5),
        ));
    }
}

/// Значок остриём в точку `tip`, по целым точкам экрана (рисунок не размывается).
fn place(node: &mut Node, tip: Vec2, size: Vec2, sf: f32) {
    let at = ((tip - Vec2::new(size.x * 0.5, size.y)) * sf).round() / sf;
    node.left = Val::Px(at.x);
    node.top = Val::Px(at.y);
    node.width = Val::Px(size.x);
    node.height = Val::Px(size.y);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_item_code_is_unique_and_reads_back() {
        let all = Item::all();
        let mut seen: HashMap<u32, Item> = HashMap::new();
        for i in &all {
            let c = held_code(Some(*i));
            assert_ne!(c, 0);
            if let Some(other) = seen.insert(c, *i) {
                // Разные предметы с одним id — один и тот же для сохранений, это не ошибка кода.
                assert_eq!(other.id(), i.id(), "коды совпали: {other:?} и {i:?}");
            }
            assert_eq!(held_item(c).map(Item::id), Some(i.id()));
        }
        assert_eq!(held_code(None), 0);
        assert_eq!(held_item(0), None);
        assert_eq!(held_item(12345), None);
    }

    #[test]
    fn pause_mark_is_a_left_arrow() {
        // Остриё слева: в средней строке пиксели левее, чем в крайних.
        let rows = crate::death_system::PAUSE_MARK;
        let left = |r: u8| (0..7).find(|i| r >> (6 - i) & 1 == 1).unwrap_or(7);
        assert!(left(rows[3]) < left(rows[0]) && left(rows[3]) < left(rows[6]));
        assert_eq!(rows[0], rows[6]);
    }
}
