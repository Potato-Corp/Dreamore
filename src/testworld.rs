//! Тестовый мир (просьба пользователя 2026-12-04): ровная серая платформа, на которой рядами
//! стоит всё, что нужно осмотреть, — постройки всех вариантов, станции, сундук с новыми вещами.
//!
//! Мир узнаётся по зерну `TEST_SEED`: рельеф плоский и серый (`terrain::raw_height`,
//! `terrain::node_color`), природы нет (`nature::plan_area`, `grass_chunk`), постройки не
//! случайные, а по сетке (`structures::sites::build` → `sites`). Кнопка «Тестовый мир» в списке
//! миров открывает сохранение `test`; если оно от старой версии (`NAME` другое) — стирает и строит
//! заново. Поэтому при каждом обновлении игры поднимать `VERSION`: мир пересоберётся с новыми
//! постройками и станциями.
//!
//! Раскладка (x — восток, z — юг; спавн в беседке у 0 0):
//! - станции — ряд у z = 14 от x = 10 на восток;
//! - постройки — ряды на север (z < 0) за шахтой лагеря: ряд на вид, колонка на вариант;
//! - все минералы самородками — два ряда к югу от станций (`mineral_spot`), по ним же
//!   `scripts\mineral_pics.ps1` снимает картинки минералов для сайта.

use crate::building::blocks::Block;
use crate::craft::SpawnPlaced;
use crate::inventory::{CHEST_SLOTS, Item, Stack};
use crate::structures::sites::{Kind, Site};
use bevy::prelude::*;

/// Зерно тестового мира (случайное зерно в него не попадёт: `random_seed` даёт другие).
pub const TEST_SEED: u32 = 0x7E57_0B1D;
/// Номер сборки тестового мира: поднять — мир пересоздастся у пользователя.
pub const VERSION: u32 = 19;
/// Id папки сохранения.
pub const SAVE_ID: &str = "test";
/// Высота платформы (море на 14,6 — его нет нигде).
pub const PLATFORM_Y: f32 = 18.0;

pub fn name() -> String {
    format!("Тестовый мир (v{VERSION})")
}

pub fn active() -> bool {
    crate::world::terrain::world_seed() == TEST_SEED
}

/// Цвет платформы: серые плитки 4 м, через 16 м линия потемнее (видно расстояния).
pub fn color(x: i32, z: i32) -> [f32; 3] {
    let line = x.rem_euclid(16) == 0 || z.rem_euclid(16) == 0;
    let tile = ((x.div_euclid(4) + z.div_euclid(4)) & 1) as f32;
    let g = if line { 0.40 } else { 0.54 + tile * 0.035 };
    [g, g, g * 1.03]
}

/// Где стоят постройки: по ряду на вид, по колонке на вариант.
pub fn sites() -> Vec<Site> {
    let rows: [(Kind, f32); 13] = [
        (Kind::Well, 18.0),
        (Kind::Tower, 24.0),
        (Kind::Cabin, 26.0),
        (Kind::Camp, 34.0),
        (Kind::Storage, 30.0),
        (Kind::Bridge, 34.0),
        (Kind::Outpost, 62.0),
        (Kind::Mine, 70.0),
        (Kind::Hq, 60.0),
        (Kind::Ruins, 30.0),
        (Kind::Boat, 24.0),
        (Kind::Fort, 110.0),
        (Kind::King, 70.0),
    ];
    let mut out = Vec::new();
    // Ряды на север, за шахтой лагеря (она у z = −17).
    let mut z = -46.0;
    for (kind, gap) in rows {
        let n = kind.variants();
        let step = gap.max(26.0) + 8.0;
        for v in 1..=n {
            let x = (v as f32 - (n as f32 + 1.0) * 0.5) * step;
            // Вариант задаёт зерно (`Site::variant`).
            // Байт 0x60: у шахты с лифтом 4 этажа (`Site::mine_floors`).
            let seed = ((v as u64 - 1) << 33) | 0x60ED;
            out.push(Site { id: 0, kind, pos: Vec2::new(x, z).round(), turn: if kind == Kind::Fort { 2 } else { 0 }, level: PLATFORM_Y, span: if kind == Kind::Bridge { 10.0 } else { 0.0 }, seed });
        }
        z -= gap + 14.0;
    }
    out
}

/// Станции и вещи у беседки: (предмет, x, z, поворот).
fn stations() -> Vec<(Item, f32, f32, f32)> {
    let row = [
        Item::Workbench,
        Item::Furnace,
        Item::Anvil,
        Item::Chest,
        Item::Campfire,
        Item::Irradiator,
        Item::TradingMachine,
        Item::RecordPlayer,
        Item::Lamp,
        Item::Torch,
        Item::Support,
    ];
    row.iter().enumerate().map(|(i, it)| (*it, 10.0 + i as f32 * 4.0, 14.0, std::f32::consts::PI))
        // v11 (Prerelease 5): верстаки у факела и костра — видна тень от огня.
        .chain([(Item::Workbench, 47.5, 14.4, 0.0), (Item::Workbench, 27.6, 14.5, 0.6), (Item::Workbench, 24.6, 13.2, 1.9)])
        .collect()
}

/// Что положить в сундук с новинками.
fn chest() -> [Option<Stack>; CHEST_SLOTS] {
    let mut s = [None; CHEST_SLOTS];
    let things: Vec<(Item, u32)> = vec![
        (Item::Coin, 64),
        (Item::Noob, 16),
        (Item::Barrel, 2),
        (Item::Tent, 1),
        (Item::Minecart, 1),
        (Item::ChestCart, 1),
        (Item::Bed, 1),
        (Item::Record(0), 1),
        // v8 (правки 2026-12-11b): двери и люки со звуком, ковёр, мебель, дрова для костра.
        (Item::Block(Block::Door), 2),
        (Item::Block(Block::Trapdoor), 2),
        (Item::Block(Block::MapleDoor), 1),
        (Item::Block(Block::MapleTrapdoor), 1),
        (Item::Block(Block::Rug), 2),
        (Item::Block(Block::Pouf), 2),
        (Item::Block(Block::Tumba), 1),
        (Item::Wood, 16),
        (Item::Block(Block::Planks), 64),
        // v9 (Part 3): факелы — расставить в шахте и проверить порыв ветра (`/mine`, `/event wind`).
        (Item::Torch, 16),
    ];
    assert!(things.len() <= CHEST_SLOTS);
    for (k, (item, n)) in things.into_iter().enumerate().take(CHEST_SLOTS) {
        s[k] = Some(Stack::new(item, n));
    }
    s
}

/// Два сундука (Part 3, этап 5): все 26 элементов таблицы Ларбадора — посмотреть новые иконки
/// и модели; во втором ещё цветы и красители этапа 2.
pub fn element_chests() -> [[Option<Stack>; CHEST_SLOTS]; 2] {
    let mut all: Vec<Stack> = crate::larbador::table().elements.iter().map(|e| Stack::new(Item::Element(e.n), 4)).collect();
    all.extend(crate::nature::flowers::Species::ALL.into_iter().map(|b| Stack::new(Item::Flower(b), 8)));
    let mut out = [[None; CHEST_SLOTS]; 2];
    for (i, s) in all.into_iter().enumerate().take(2 * CHEST_SLOTS) {
        out[i / CHEST_SLOTS][i % CHEST_SLOTS] = Some(s);
    }
    out
}

/// Где лежит самородок минерала номер `i` (`Mineral::ALL`).
pub fn mineral_spot(i: usize) -> Vec3 {
    let (row, col) = (i / 26, i % 26);
    Vec3::new(-28.0 + col as f32 * 2.2, PLATFORM_Y + 0.2, 24.0 + row as f32 * 3.0)
}

pub struct TestWorldPlugin;

impl Plugin for TestWorldPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (furnish, minerals).run_if(crate::save::world_ready));
    }
}

/// Все минералы самородками в два ряда (один раз на мир).
fn minerals(mut commands: Commands, mut stocked: ResMut<crate::structures::Stocked>, screen: Res<crate::menu::Screen>, assets: Option<Res<crate::camp::underground::NuggetAssets>>) {
    const MARK: u32 = 0x7E57_0001;
    let Some(a) = assets else { return };
    if !active() || *screen != crate::menu::Screen::Playing || !stocked.0.insert(MARK) {
        return;
    }
    for (i, m) in crate::camp::ore::Mineral::ALL.into_iter().enumerate() {
        crate::camp::underground::spawn_nugget(&mut commands, &a, m, mineral_spot(i), Vec3::ZERO, 0.0, 1.0);
    }
}

/// Первый кадр тестового мира: станции и сундук с вещами. Ставится один раз на мир: признак —
/// в `structures::Stocked` (сохраняется вместе с миром).
fn furnish(mut stocked: ResMut<crate::structures::Stocked>, screen: Res<crate::menu::Screen>, mut place: MessageWriter<SpawnPlaced>) {
    const MARK: u32 = 0x7E57_0000;
    if !active() || *screen != crate::menu::Screen::Playing || !stocked.0.insert(MARK) {
        return;
    }
    for (item, x, z, yaw) in stations() {
        let store = (item == Item::Chest).then(chest);
        place.write(SpawnPlaced { item, at: Vec3::new(x, PLATFORM_Y - 0.06, z), yaw, store });
    }
    // v10: сундуки с элементами Ларбадора рядом с Облучателем (он на x = 30).
    for (k, store) in element_chests().into_iter().enumerate() {
        place.write(SpawnPlaced { item: Item::Chest, at: Vec3::new(29.0 + k as f32 * 2.0, PLATFORM_Y - 0.06, 18.0), yaw: std::f32::consts::PI, store: Some(store) });
    }
    // v13 (Update 6.1): сундук для посевов, саженцев, рыбалки и высших уровней — как в мире патча.
    let store = crate::patchworld::update61_chest();
    place.write(SpawnPlaced { item: Item::Chest, at: Vec3::new(33.0, PLATFORM_Y - 0.06, 18.0), yaw: std::f32::consts::PI, store: Some(store) });
    // v14 (Update 6.2): сундук с новыми блоками.
    place.write(SpawnPlaced { item: Item::Chest, at: Vec3::new(35.0, PLATFORM_Y - 0.06, 18.0), yaw: std::f32::consts::PI, store: Some(crate::patchworld::update62_chest()) });
    crate::building::placement::decor_show(IVec3::new(2, 21, 42));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_variant_of_every_structure_is_on_the_platform() {
        let s = sites();
        for k in Kind::ALL {
            let mut v: Vec<u8> = s.iter().filter(|x| x.kind == k).map(Site::variant).collect();
            v.sort();
            assert_eq!(v, (1..=k.variants()).collect::<Vec<_>>(), "{k:?}");
        }
        // Не налезают друг на друга.
        for (i, a) in s.iter().enumerate() {
            for b in &s[i + 1..] {
                assert!(a.pos.distance(b.pos) > 20.0, "{:?} {:?}", a.kind, b.kind);
            }
        }
    }
}
