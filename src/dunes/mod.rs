//! Дюны: мёртвая зона у края мира и Кевин, песчаный левиафан (промпт — docs/archive/KEVIN.md).
//!
//! Устройство:
//! - Зона (`zone`) — биом Дюн из `terrain::biome_at`: граница там, где вес Дюн 0,5
//!   (`DUNES_FROM + DUNES_BLEND / 2` по `terrain::edge_dist`). Внутри — на 8 м дальше границы,
//!   снаружи — на 8 м ближе, поэтому на кромке ничего не мигает. `DeadZone::fade` (0..1 за 3 с)
//!   гасит птиц (`qol::birds`) и включает пул песчинок ветра. Цветокоррекции нет: у пиксельного
//!   экрана нет дешёвой униформы оттенка.
//! - Баннеры (`banner`) — плашка вверху по центру в стиле терминала смерти, но шрифтом игры
//!   DreamoreMono: в Sixtyfour терминала нет кириллицы. Правила показа — чистая `BannerRules`
//!   (вход раз в 60 с, слежка раз в 60 с, «первая встреча» раз на сохранение, ничего во время
//!   смерти); один баннер на экране, следующий ждёт в очереди из одного места.
//! - Вибрация (`seismo`) — `Vibration` 0..1,5 копится только в зоне и на песке. Песок: `terrain::ground_at`
//!   = Sand и ноги не выше рельефа на 0,35 м (иначе игрок стоит на камне или постройке). Скорость
//!   из `Player::velocity`, бег из `Exertion`, присед из `rules::Crouch`, приземление — переход
//!   `on_ground`, удары по песку — `viewmodel::ToolImpact`, блоки — `building::BuildSound`.
//!   Сейсмограф — картинка 68x15 под подписью координат миникарты, 20 отсчётов в секунду;
//!   шкалы HUD сдвигаются ниже на его высоту (`SeismoStrip::reserved`).
//! - Кевин (`kevin`) — пока только `tuning` (все числа) и `KevinSignal` (гул и атака для ленты).
//!   Дальше по этапам: тело (`body`), ИИ под песком, атака (`attack`), следы на песке (`surface_fx`).
//!   Общей системы врагов нет; имена `Kevin*`, хуки через ресурсы и сообщения, чтобы потом
//!   перенести в неё.
//! - Звук: своих звуков в игре нет, поэтому только крючки — сообщение `DunesSound` (разовые)
//!   и ресурс `DunesAudio` (громкость петель: ветер, гул).
//! - Сохранение: строки `dunes <флаг>` (`save_lines` / `load`), новый мир — `reset`.
//! - Отладка (только debug-сборка): Alt+1 — в Дюны (и команда чата /dunes).

pub mod banner;
pub mod kevin;
pub mod seismo;
pub mod zone;

use bevy::prelude::*;

/// Звуковые крючки Дюн (звуков в игре пока нет).
#[derive(Message, Clone, Copy, Debug, PartialEq)]
#[allow(dead_code)]
pub enum DunesSound {
    BannerTick,
    BannerAlarm,
    TrackingStart,
    BreachRoar,
    SandPour,
    JawOpen,
    JawTremble,
    SlamBoom,
    Dive,
    NearMissWhoosh,
}

/// Громкость звуковых петель 0..1 (ветер зоны, гул Кевина под песком).
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct DunesAudio {
    pub wind: f32,
    pub rumble: f32,
}

/// Флаги, которые живут в сохранении.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct DunesFlags {
    /// Игрок хоть раз был в мёртвой зоне (первый показ Кевина — через 25–40 с после этого).
    pub visited: bool,
    /// Кевина уже видели: баннер «ошибка классификации» больше не показывается.
    pub kevin_seen: bool,
}

pub fn save_lines(world: &World) -> Vec<String> {
    let f = world.resource::<DunesFlags>();
    let mut out = Vec::new();
    if f.visited {
        out.push("visited".to_string());
    }
    if f.kevin_seen {
        out.push("seen".to_string());
    }
    out
}

pub fn load(world: &mut World, lines: &[String]) {
    let has = |k: &str| lines.iter().any(|l| l.trim() == k);
    *world.resource_mut::<DunesFlags>() = DunesFlags { visited: has("visited"), kevin_seen: has("seen") };
}

/// Новый мир: флаги и зона с нуля.
pub fn reset(world: &mut World) {
    *world.resource_mut::<DunesFlags>() = DunesFlags::default();
    *world.resource_mut::<zone::DeadZone>() = zone::DeadZone::default();
    *world.resource_mut::<seismo::Vibration>() = seismo::Vibration::default();
    world.resource_mut::<banner::Banners>().clear();
    kevin::reset(world);
}

pub struct DunesPlugin;

impl Plugin for DunesPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<DunesSound>()
            .init_resource::<DunesAudio>()
            .init_resource::<DunesFlags>()
            .add_plugins((zone::plugin, banner::plugin, seismo::plugin, kevin::plugin));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_survive_save_lines() {
        let mut w = World::new();
        w.insert_resource(DunesFlags { visited: true, kevin_seen: true });
        let lines = save_lines(&w);
        w.insert_resource(DunesFlags::default());
        load(&mut w, &lines);
        assert_eq!(*w.resource::<DunesFlags>(), DunesFlags { visited: true, kevin_seen: true });
        load(&mut w, &[]);
        assert_eq!(*w.resource::<DunesFlags>(), DunesFlags::default());
    }
}
