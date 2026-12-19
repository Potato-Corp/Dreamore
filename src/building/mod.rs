//! Строительство: блоки по сетке `grid::CELL` (0,9 м: игрок ростом в два блока). Промпт пользователя и этапы — `docs/archive/BUILDING.md`.
//!
//! - Рельеф — гладкая сетка высот (не воксели), шахта под ней — поле плотности. «Твёрдо ли в точке»
//!   отвечает `grid::terrain_solid`: в объёме шахты `mine::solid`, иначе высота `mine::terrain_ground`.
//! - Внутри модуля всё в клетках, наружу — метры (меши и призрак просто с масштабом). В клетке до 8 октантов (`Part::mask`, бит = x + 2y + 4z). Любая форма — маска;
//!   части делят клетку, если маски не пересекаются. Двери, стекло и мебель получат свои объёмы.
//! - `Grid` — обычная структура без ECS (всё тестируется), живёт в `static GRID`, как выкопанная
//!   земля в `terrain`: её читают пол предметов, лучи, станции. Нет построек — быстрый выход (`ANY`).
//! - Меш — один на (чанк 16³, материал), внутренние грани не строятся. Пересборка по флагу, не дольше
//!   `chunk_mesh::BUDGET` за кадр. Материалы — `PixelMat` (общие свет, тени, тексели), узоры 6–9 (тоже в клетках)
//!   в pixel_surface.wesl. Щель под блоком на неровной земле закрывает «юбка» (только картинка).
//! - Столкновения без физических тел: `colliders` собирает коробки из клеток вокруг игрока на лету.
//! - Призрак — одна сущность, меш меняется только при смене части. Шейдер ghost.wesl: без смешивания,
//!   дизеринг Байера, линии в пикселях маленькой картинки, ореол — вывернутая раздутая оболочка.
//! - Ставит ПКМ (просьба пользователя, как в майне; станции — ЛКМ), V поворачивает (R занята второй рукой).
//! - Удар: `Strike` (как для камней и пальм) + таблица `breaking::affinity`. Пустая рука, блоки и ресурсы
//!   бьют сами (`breaking::punch`), потому что без инструмента `Strike` не бывает.
//! - Порядок попаданий: блок — препятствие для `mining::strike`, `craft::hit_station` и E.
//! - Станции (`stations`) — две клетки `FULL`: `Part::mate` находит вторую, `Grid` добавляет и снимает обе,
//!   бит 4 в `orient` — вторая клетка (в сохранение не пишется). Окно 3×3 — `crafting_ui`, рецепты — `recipes`.
//! - Двери и люки (`doors`) занимают клетки целиком (`FULL`, дверь — две), но луч и тело видят полотно: `Part::boxes` и
//!   `Part::body`. Биты `orient`: 8 — открыто, 16 — петли справа (у люка — верх клетки). E переключает `Grid::toggle`.
//! - Стекло (`glass`): материал окон Velora (`WindowMat`, режим 3 — рама по uv), соседние грани не прячет (`Grid::cover`).
//!   Панель — тонкие полосы, связи в `orient` ведёт `Grid::relink`. Гнутое стекло (`curved_glass`) — до 9 клеток
//!   по двум точкам: `Part::pieces`, номер клетки в `orient`, меш строит угловая.
//! - Мебель (`furniture`): стулья, столы, пуфики, тумбы, лампа — модели, как двери; коробки — `furniture::boxes`.
//!   Вид и материал — `furniture::look`, гладкие меши в мире — `furniture_smooth`, кубики только для иконки и руки. Скаты, углы, конёк и арка (`slopes`) — в меше чанка,
//!   занятость масками, соседние грани не прячут. Колонны, мосты, пьедестал, рамка, статуя — `decor`, предметы на них — `display`.
//! - Блоки из минералов — `blocks::GEMS`: палитра кристалла, узоры `Gem` и `GemTile` в pixel_surface.wesl.
//! - Форма, половина, четверть и поворот — `Block::pose` и `placement::aimed` по точке прицела.
//! - Сохранение: строка `cell 0.9` (без неё сетка была 1 м, `save::migrate`), потом `part x y z вид маска поворот`, по чанкам; в старых сохранениях их нет.

pub mod blocks;
pub mod breaking;
pub mod chunk_mesh;
pub mod colliders;
pub mod curved_glass;
pub mod decor;
pub mod display;
pub mod doors;
pub mod furniture;
pub mod furniture_smooth;
pub mod ghost;
pub mod glass;
pub mod grid;
pub mod hint;
pub mod crafting_ui;
pub mod placement;
pub mod recipes;
pub mod save;
pub mod shapes;
pub mod slopes;
pub mod smooth_parts;
pub mod stations;

use bevy::prelude::*;

/// Постройку поставили или сломали: сюда подключатся звуки.
#[derive(Message, Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct BuildSound {
    pub placed: bool,
    pub block: blocks::Block,
    pub at: Vec3,
}

/// Дверь или люк открыли или закрыли: звук играет `sound::doors`.
#[derive(Message, Clone, Copy, Debug)]
pub struct DoorSound {
    pub open: bool,
    pub block: blocks::Block,
    pub at: Vec3,
}

pub struct BuildingPlugin;

impl Plugin for BuildingPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<BuildSound>().add_message::<DoorSound>().add_plugins((chunk_mesh::plugin, ghost::plugin, placement::plugin, breaking::plugin, stations::plugin, doors::plugin, furniture::plugin, display::plugin, glass::plugin, crafting_ui::plugin, hint::plugin));
    }
}

/// Убрать все постройки (новый мир или загрузка).
pub fn reset(world: &mut World) {
    grid::with_mut(grid::Grid::clear);
    chunk_mesh::reset(world);
    breaking::reset(world);
}

/// Цель ближе блока меньше чем на столько всё ещё считается самим блоком (луч по земле шагает).
pub const BEHIND: f32 = 0.1;

/// Сквозь блоки ничего не взять и не открыть на E.
fn wall_for_interact(cam: Query<&GlobalTransform, With<crate::player::PlayerCamera>>, mut interact: ResMut<crate::drops::Interact>) {
    let hit = cam.single().ok().and_then(|c| grid::ray(c.translation(), c.forward().as_vec3(), crate::drops::REACH));
    // Запас: цель меряется до середины предмета, а он лежит на блоке.
    interact.wall = hit.map(|h| h.t + 0.5);
}
