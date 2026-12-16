//! QoL-апдейт: промпт пользователя дословно — docs/archive/QOL.md, этапы там же (раздел 8 и добавления 11–13).
//!
//! Что нашлось в игре и как под это подстроено:
//! - Bevy 0.20.1. Все шейдеры мира идут через `apply_pbr_lighting`, потом квантование и дизер,
//!   поэтому точечный свет Bevy уже ступенчатый. Своего массива ламп не нужно: `LightSource`
//!   управляет обычным `PointLight`.
//! - Факелы шахты и свечение руды живут в своём бюджете (`underground::light_budget`, 24 лампы),
//!   фонарь, печь и налобный свет — сами по себе. `LightManager` раздаёт 8 ламп только новым
//!   источникам (факелы игрока, потом костёр и минералы).
//! - Постройки: `craft::Placed` + `SpawnPlaced` + строка `placed` в сохранении. Факел — такая же
//!   постройка; настенный отличается углом: в сообщении и файле к повороту прибавлено `WALL_YAW`.
//! - Уголь уже есть: `Item::Ore(Mineral::Coal)`, добывается в шахте. Отдельный предмет не нужен.
//! - Дерево — `Item::Wood` (id `wood`).
//! - Пламя — 4 кадра вокселей, кадр меняется 8 раз в секунду (как огонь печи), без нового шейдера.
//! - Ставится всё на ЛКМ, забирается на E: так у остальных построек.
//! - Вторая рука — `Inventory::off` (клетка `OFF`), обмен F, использование R, клавиши в settings.txt.
//! - При смерти вещи в игре не выпадают, поэтому и вторая рука остаётся.
//! - Стены — только камень шахты: стволы и камни на суше можно сломать, факел повис бы.
//! - Костёр (`campfire`): все постройки всегда загружены, отдельной подгрузки нет; в сохранении — время,
//!   когда догорит (по часам суток), и решётка. Готовили раньше только в печи: жарятся рыба и картошка.

pub mod anvil;
pub mod auto_replace;
pub mod birds;
pub mod campfire;
pub mod chest_buttons;
pub mod fuel;
pub mod held_light;
pub mod lamp_swing;
pub mod light_sources;
pub mod offhand;
pub mod torch;
pub mod zoom;

use bevy::prelude::*;

pub struct QolPlugin;

impl Plugin for QolPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((light_sources::LightSourcesPlugin, torch::TorchPlugin, campfire::CampfirePlugin, fuel::FuelPlugin, offhand::OffhandPlugin, auto_replace::AutoReplacePlugin, chest_buttons::ChestButtonsPlugin, birds::BirdsPlugin, held_light::HeldLightPlugin, lamp_swing::LampSwingPlugin, zoom::ZoomPlugin));
    }
}
