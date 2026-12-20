//! Крафт (этап 4): рецепты, верстак и печь в мире.
//!
//! Руками крафтится мелочь (верёвка, верстак). Рядом с верстаком открываются рецепты посложнее,
//! рядом с печью — плавка: печь работает не сразу, а по `SMELT_SECS` на штуку, готовое вылетает
//! из топки в инвентарь. Рецепт — чистая функция над инвентарём (`missing`, `take`), с тестами.
//! Верстак и печь ставятся ЛКМ, открывают окно крафта по E, забираются ударом топора или кирки.

pub(crate) mod art;
pub mod models;
pub mod pins;
pub mod smooth;
pub(crate) mod ring;
pub(crate) mod ui;
pub(crate) use ui::CraftPanel;

use crate::building::blocks::Block;
use crate::drops::{Aiming, Interact, ray_hit};
use crate::hands::Strike;
use crate::inventory::{CHEST_SLOTS, ChestView, Gain, Inventory, InventoryUi, Item, Notice, Stack, Tool};
use crate::nature::Obstacles;
use crate::nature::flowers::Species as Bloom;
use crate::player::{MouseCaptured, Player, PlayerCamera};
use crate::water::WATER_Y;
use crate::world::terrain;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::collections::VecDeque;

/// Где делается рецепт.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Station {
    Hand,
    Workbench,
    Furnace,
}

impl Station {
    pub fn name(self) -> &'static str {
        match self {
            Station::Hand => "руками",
            Station::Workbench => "верстак",
            Station::Furnace => "печь",
        }
    }
}

/// Длина цепочки подвесного фонаря в кубиках.
pub(crate) const LAMP_CHAIN: i32 = 5;

/// Что нужно для рецепта.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Need {
    Item(Item, u32),
    /// Любая сырая рыба.
    AnyFish(u32),
    /// Топливо на столько плавок (`qol::fuel`).
    Fuel(u32),
}

impl Need {
    pub fn count(self) -> u32 {
        match self {
            Need::Item(_, n) | Need::AnyFish(n) | Need::Fuel(n) => n,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Need::Item(i, _) => i.name(),
            Need::AnyFish(_) => "Любой улов",
            Need::Fuel(_) => "Топливо",
        }
    }

    /// Сколько такого есть в инвентаре.
    pub fn have(self, inv: &Inventory) -> u32 {
        self.have_with(inv, 0)
    }

    /// То же с жаром, который остался в печи.
    pub fn have_with(self, inv: &Inventory, heat: u32) -> u32 {
        if let Need::Fuel(_) = self {
            return crate::qol::fuel::smelts(inv, heat);
        }
        inv.slots
            .iter()
            .chain([&inv.off])
            .flatten()
            .filter(|s| match self {
                Need::Item(i, _) => s.item.fits(i),
                Need::AnyFish(_) => matches!(s.item, Item::Fish(_)),
                Need::Fuel(_) => false,
            })
            .map(|s| s.count)
            .sum()
    }
}

pub struct Recipe {
    pub out: Item,
    pub count: u32,
    pub needs: &'static [Need],
    /// Уровень материала лезвия у инструмента (0 дерево, 1 камень; `inventory::mods::Material`).
    pub tier: u8,
    pub at: Station,
}

impl Recipe {
    /// Что выходит одной штукой: у инструмента — с лезвием своего уровня (для иконки и крафта).
    pub fn stack(&self) -> Stack {
        let mut s = Stack::new(self.out, self.count);
        if self.tier > 0 && self.out.upgradable() {
            s.mods.parts[crate::inventory::mods::BLADE] = self.tier;
        }
        s
    }
}

/// Деревянные инструменты, после которых открываются каменные (без лопаты и молота).
pub const STONE_UNLOCK: [Item; 4] = [Item::Pickaxe, Item::Axe, Item::Sword, Item::Scythe];

/// Все рецепты. Новый рецепт — новая строка.
pub const RECIPES: &[Recipe] = &[
    Recipe {
        out: Item::Torch,
        count: crate::qol::torch::TORCH_CRAFT_YIELD,
        needs: &[Need::Item(Item::Wood, 1), Need::Item(Item::Ore(crate::camp::ore::Mineral::Coal), 1)],
        tier: 0, at: Station::Hand,
    },
    // Древесный уголь светит не хуже: первый свет нужен до шахты.
    Recipe { out: Item::Torch, count: crate::qol::torch::TORCH_CRAFT_YIELD, needs: &[Need::Item(Item::Wood, 1), Need::Item(Item::Charcoal, 1)], tier: 0, at: Station::Hand },
    Recipe { out: Item::Campfire, count: 1, needs: &[Need::Item(Item::Wood, 2), Need::Item(Item::Stone, 3)], tier: 0, at: Station::Hand },
    Recipe { out: Item::Rope, count: 1, needs: &[Need::Item(Item::Fiber, 3)], tier: 0, at: Station::Hand },
    Recipe { out: Item::Compost, count: 2, needs: &[Need::Item(Item::Fiber, 6), Need::Item(Item::Dirt, 1)], tier: 0, at: Station::Hand },
    Recipe { out: Item::Compost, count: 2, needs: &[Need::Item(Item::AmberGrass, 6), Need::Item(Item::Dirt, 1)], tier: 0, at: Station::Hand },
    Recipe { out: Item::Compost, count: 2, needs: &[Need::Item(Item::Potato, 2), Need::Item(Item::Dirt, 1)], tier: 0, at: Station::Hand },
    Recipe { out: Item::Rope, count: 1, needs: &[Need::Item(Item::AmberGrass, 3)], tier: 0, at: Station::Hand },
    Recipe { out: Item::Rope, count: 1, needs: &[Need::Item(Item::Reed, 3)], tier: 0, at: Station::Hand },
    // Ковёр: нитки (верёвка) и ягоды на краску.
    Recipe { out: Item::Block(Block::Rug), count: 1, needs: &[Need::Item(Item::Rope, 4), Need::Item(Item::Berries, 3)], tier: 0, at: Station::Workbench },
    Recipe {
        out: Item::Workbench,
        count: 1,
        needs: &[Need::Item(Item::Wood, 12), Need::Item(Item::Rope, 2)],
        tier: 0, at: Station::Hand,
    },
    Recipe {
        out: Item::Furnace,
        count: 1,
        needs: &[Need::Item(Item::Stone, 16), Need::Item(Item::Wood, 4)],
        tier: 0, at: Station::Workbench,
    },
    Recipe {
        out: Item::FishingRod,
        count: 1,
        needs: &[Need::Item(Item::Wood, 4), Need::Item(Item::Rope, 2)],
        tier: 0, at: Station::Workbench,
    },
    Recipe {
        out: Item::FishBasket,
        count: 1,
        needs: &[Need::Item(Item::Fiber, 8), Need::Item(Item::Rope, 1)],
        tier: 0, at: Station::Workbench,
    },
    Recipe {
        out: Item::Glass,
        count: 1,
        needs: &[Need::Item(Item::Sand, 1), Need::Fuel(1)],
        tier: 0, at: Station::Furnace,
    },
    Recipe {
        out: Item::Brick,
        count: 2,
        needs: &[Need::Item(Item::Stone, 2), Need::Fuel(1)],
        tier: 0, at: Station::Furnace,
    },
    Recipe {
        out: Item::Chest,
        count: 1,
        needs: &[Need::Item(Item::Wood, 8), Need::Item(Item::Stone, 1)],
        tier: 0, at: Station::Workbench,
    },
    Recipe {
        out: Item::Hammer,
        count: 1,
        needs: &[Need::Item(Item::IronIngot, 3), Need::Item(Item::Wood, 2), Need::Item(Item::Rope, 1)],
        tier: 0, at: Station::Workbench,
    },
    Recipe {
        out: Item::EarthStaff,
        count: 1,
        needs: &[Need::Item(Item::Wood, 2), Need::Item(Item::Dirt, 5)],
        tier: 0, at: Station::Workbench,
    },
    Recipe {
        out: Item::Support,
        count: 2,
        needs: &[Need::Item(Item::Wood, 4), Need::Item(Item::Rope, 1)],
        tier: 0, at: Station::Workbench,
    },
    Recipe {
        out: Item::IronIngot,
        count: 1,
        needs: &[Need::Item(Item::Ore(crate::camp::ore::Mineral::Iron), 2), Need::Fuel(1)],
        tier: 0, at: Station::Furnace,
    },
    Recipe {
        out: Item::GoldIngot,
        count: 1,
        needs: &[Need::Item(Item::Ore(crate::camp::ore::Mineral::Gold), 2), Need::Fuel(1)],
        tier: 0, at: Station::Furnace,
    },
    Recipe {
        out: Item::Bread,
        count: 1,
        needs: &[Need::Item(Item::Wheat, 3), Need::Fuel(1)],
        tier: 0, at: Station::Furnace,
    },
    Recipe {
        out: Item::Irradiator,
        count: 1,
        needs: &[
            Need::Item(Item::IronIngot, 12),
            Need::Item(Item::GoldIngot, 4),
            Need::Item(Item::Glass, 6),
            Need::Item(Item::Pearl, 2),
            Need::Item(Item::Ore(crate::camp::ore::Mineral::Amethyst), 3),
            Need::Item(Item::Ore(crate::camp::ore::Mineral::Ruby), 2),
            Need::Item(Item::Ore(crate::camp::ore::Mineral::Emerald), 2),
            Need::Item(Item::Ore(crate::camp::ore::Mineral::Labradorite), 1),
        ],
        tier: 0, at: Station::Workbench,
    },
    Recipe {
        out: Item::TradingMachine,
        count: 1,
        needs: &[Need::Item(Item::IronIngot, 8), Need::Item(Item::GoldIngot, 1), Need::Item(Item::Glass, 4), Need::Item(Item::Coin, 3)],
        tier: 0, at: Station::Workbench,
    },
    Recipe {
        out: Item::RecordPlayer,
        count: 1,
        needs: &[Need::Item(Item::Wood, 10), Need::Item(Item::GoldIngot, 2), Need::Item(Item::IronIngot, 2), Need::Item(Item::Rope, 1)],
        tier: 0, at: Station::Workbench,
    },
    Recipe {
        out: Item::Anvil,
        count: 1,
        needs: &[Need::Item(Item::IronIngot, 16), Need::Item(Item::GoldIngot, 2)],
        tier: 0, at: Station::Workbench,
    },
    Recipe {
        out: Item::Block(Block::Locksmith),
        count: 1,
        needs: &[Need::Item(Item::Wood, 12), Need::Item(Item::Stone, 4), Need::Item(Item::IronIngot, 2)],
        tier: 0, at: Station::Workbench,
    },
    Recipe {
        out: Item::Block(Block::Kiln),
        count: 1,
        needs: &[Need::Item(Item::Brick, 12), Need::Item(Item::Stone, 8)],
        tier: 0, at: Station::Workbench,
    },
    Recipe {
        out: Item::BakedPotato,
        count: 1,
        needs: &[Need::Item(Item::Potato, 1), Need::Fuel(1)],
        tier: 0, at: Station::Furnace,
    },
    Recipe {
        out: Item::RoastedAcorn,
        count: 1,
        needs: &[Need::Item(Item::Acorn, 3), Need::Fuel(1)],
        tier: 0, at: Station::Furnace,
    },
    Recipe {
        out: Item::BerryPie,
        count: 1,
        needs: &[Need::Item(Item::Wheat, 3), Need::Item(Item::Berries, 4), Need::Fuel(1)],
        tier: 0, at: Station::Furnace,
    },
    Recipe { out: Item::Bottle, count: 1, needs: &[Need::Item(Item::Glass, 1)], tier: 0, at: Station::Workbench },
    Recipe { out: Item::Bucket, count: 1, needs: &[Need::Item(Item::IronIngot, 3)], tier: 0, at: Station::Workbench },
    Recipe { out: Item::IronHook, count: 1, needs: &[Need::Item(Item::IronIngot, 1)], tier: 0, at: Station::Hand },
    Recipe { out: Item::GoldHook, count: 1, needs: &[Need::Item(Item::GoldIngot, 1)], tier: 0, at: Station::Hand },
    Recipe { out: Item::Coin, count: 3, needs: &[Need::Item(Item::GoldIngot, 1)], tier: 0, at: Station::Hand },
    Recipe { out: Item::Charcoal, count: 2, needs: &[Need::Item(Item::Wood, 3)], tier: 0, at: Station::Furnace },
    Recipe {
        out: Item::CookedFish,
        count: 1,
        needs: &[Need::AnyFish(1), Need::Fuel(1)],
        tier: 0, at: Station::Furnace,
    },
    // Деревянные инструменты: только дерево и верёвка (просьба 2026-12-04).
    Recipe { out: Item::Pickaxe, count: 1, needs: &[Need::Item(Item::Wood, 5), Need::Item(Item::Rope, 1)], tier: 0, at: Station::Workbench },
    Recipe { out: Item::Axe, count: 1, needs: &[Need::Item(Item::Wood, 5), Need::Item(Item::Rope, 1)], tier: 0, at: Station::Workbench },
    Recipe { out: Item::Sword, count: 1, needs: &[Need::Item(Item::Wood, 4), Need::Item(Item::Rope, 1)], tier: 0, at: Station::Workbench },
    Recipe { out: Item::Scythe, count: 1, needs: &[Need::Item(Item::Wood, 5), Need::Item(Item::Rope, 1)], tier: 0, at: Station::Workbench },
    Recipe { out: Item::Shovel, count: 1, needs: &[Need::Item(Item::Wood, 4), Need::Item(Item::Rope, 1)], tier: 0, at: Station::Workbench },
    // Каменные: открываются, когда сделаны все деревянные (`STONE_UNLOCK`); дальше — наковальня.
    Recipe { out: Item::Pickaxe, count: 1, needs: &[Need::Item(Item::Wood, 2), Need::Item(Item::Stone, 4), Need::Item(Item::Rope, 1)], tier: 1, at: Station::Workbench },
    Recipe { out: Item::Axe, count: 1, needs: &[Need::Item(Item::Wood, 2), Need::Item(Item::Stone, 4), Need::Item(Item::Rope, 1)], tier: 1, at: Station::Workbench },
    Recipe { out: Item::Sword, count: 1, needs: &[Need::Item(Item::Wood, 1), Need::Item(Item::Stone, 5), Need::Item(Item::Rope, 1)], tier: 1, at: Station::Workbench },
    Recipe { out: Item::Scythe, count: 1, needs: &[Need::Item(Item::Wood, 2), Need::Item(Item::Stone, 3), Need::Item(Item::Rope, 1)], tier: 1, at: Station::Workbench },
    Recipe { out: Item::Shovel, count: 1, needs: &[Need::Item(Item::Wood, 2), Need::Item(Item::Stone, 3), Need::Item(Item::Rope, 1)], tier: 1, at: Station::Workbench },
    // Палатка открыта сразу.
    Recipe { out: Item::Tent, count: 1, needs: &[Need::Item(Item::Fiber, 10), Need::Item(Item::Wood, 3), Need::Item(Item::Rope, 2)], tier: 0, at: Station::Workbench },
    Recipe { out: Item::Minecart, count: 1, needs: &[Need::Item(Item::IronIngot, 5)], tier: 0, at: Station::Workbench },
    Recipe { out: Item::ChestCart, count: 1, needs: &[Need::Item(Item::Minecart, 1), Need::Item(Item::Chest, 1)], tier: 0, at: Station::Workbench },
    Recipe { out: Item::Bed, count: 1, needs: &[Need::Item(Item::Wood, 4), Need::Item(Item::Fiber, 8)], tier: 0, at: Station::Workbench },
    // Красители из цветов (правки 2026-12-12): два цветка — одна баночка.
    Recipe { out: Item::Dye(Bloom::Daisy), count: 1, needs: &[Need::Item(Item::Flower(Bloom::Daisy), 2)], tier: 0, at: Station::Workbench },
    Recipe { out: Item::Dye(Bloom::Buttercup), count: 1, needs: &[Need::Item(Item::Flower(Bloom::Buttercup), 2)], tier: 0, at: Station::Workbench },
    Recipe { out: Item::Dye(Bloom::Cornflower), count: 1, needs: &[Need::Item(Item::Flower(Bloom::Cornflower), 2)], tier: 0, at: Station::Workbench },
    Recipe { out: Item::Dye(Bloom::Poppy), count: 1, needs: &[Need::Item(Item::Flower(Bloom::Poppy), 2)], tier: 0, at: Station::Workbench },
    Recipe { out: Item::Dye(Bloom::Clover), count: 1, needs: &[Need::Item(Item::Flower(Bloom::Clover), 2)], tier: 0, at: Station::Workbench },
    // Пустая капсула: свой текст пишут при установке. Изумруд — на зелёную линзу.
    Recipe {
        out: Item::Projector,
        count: 1,
        needs: &[Need::Item(Item::IronIngot, 3), Need::Item(Item::Glass, 2), Need::Item(Item::Ore(crate::camp::ore::Mineral::Emerald), 1)],
        tier: 0, at: Station::Workbench,
    },
    Recipe { out: Item::BrownDye, count: 1, needs: &[Need::Item(Item::Reed, 2)], tier: 0, at: Station::Workbench },
];

/// Сколько секунд печь плавит одну партию.
pub const SMELT_SECS: f32 = 3.0;
/// Дальше этого от верстака или печи их рецепты недоступны, м.
pub const NEAR: f32 = 3.5;

/// Чего не хватает (пусто — можно делать).
pub fn missing(inv: &Inventory, r: &Recipe) -> Vec<Need> {
    missing_with(inv, r, 0)
}

/// То же у печи, где остался жар.
pub fn missing_with(inv: &Inventory, r: &Recipe, heat: u32) -> Vec<Need> {
    r.needs.iter().copied().filter(|n| n.have_with(inv, heat) < n.count()).collect()
}

/// Что выйдет на самом деле: жареная рыба — того вида, который заберёт `take` (с конца).
pub fn output(inv: &Inventory, r: &Recipe) -> Item {
    if r.out != Item::CookedFish {
        return r.out;
    }
    let fish = inv.slots.iter().rev().chain([&inv.off]).flatten().find_map(|s| if let Item::Fish(k) = s.item { Some(k) } else { None });
    fish.map_or(r.out, Item::Cooked)
}

/// Забрать из инвентаря всё для рецепта. Если чего-то не хватает, инвентарь не меняется.
pub fn take(inv: &mut Inventory, r: &Recipe, heat: &mut u32) -> bool {
    if !missing_with(inv, r, *heat).is_empty() {
        return false;
    }
    for need in r.needs {
        if let Need::Fuel(n) = *need {
            crate::qol::fuel::burn(inv, heat, n);
            continue;
        }
        let mut left = need.count();
        // С конца: сначала тратится рюкзак, а не хотбар.
        // Вторая рука — последней.
        let (slots, off) = (&mut inv.slots, &mut inv.off);
        for slot in slots.iter_mut().rev().chain([off]) {
            if left == 0 {
                break;
            }
            let Some(s) = slot.as_mut() else {
                continue;
            };
            let fits = match *need {
                Need::Item(i, _) => s.item.fits(i),
                Need::AnyFish(_) => matches!(s.item, Item::Fish(_)),
                Need::Fuel(_) => false,
            };
            if !fits {
                continue;
            }
            let n = s.count.min(left);
            s.count -= n;
            left -= n;
            if s.count == 0 {
                *slot = None;
            }
        }
    }
    true
}

/// Поставленная постройка.
#[derive(Component)]
pub struct Placed {
    pub item: Item,
    obstacle: u32,
}

impl Placed {
    /// Номер препятствия (убрать вместе с постройкой).
    pub fn obstacle(&self) -> u32 {
        self.obstacle
    }

    /// Для тестов: станция без препятствия.
    #[cfg(test)]
    pub fn test(item: Item) -> Self {
        Placed { item, obstacle: 0 }
    }
}

/// Печь: очередь партий и сколько осталось до готовности текущей.
#[derive(Component, Default)]
pub struct Furnace {
    pub jobs: VecDeque<(Item, u32)>,
    pub t: f32,
    /// Несгоревший остаток топлива (`qol::fuel`).
    pub heat: u32,
    /// Сколько ещё гореть после последней партии, с.
    glow: f32,
    /// Мультиплеер: у другого игрока эта печь плавит — огонь и свет горят и здесь (сама не плавит).
    pub remote_lit: bool,
    frame: u32,
    flick: f32,
    ember: f32,
}

#[derive(Component)]
struct FireMesh;

#[derive(Component)]
struct FireLight;

/// Искра из топки.
#[derive(Component)]
struct Ember {
    vel: Vec3,
    life: f32,
}

/// Восстановить постройку из сохранения.
#[derive(Message, Clone, Copy, Debug)]
pub struct SpawnPlaced {
    pub item: Item,
    pub at: Vec3,
    pub yaw: f32,
    /// Содержимое сундука.
    pub store: Option<[Option<Stack>; CHEST_SLOTS]>,
}

/// Что лежит в сундуке.
#[derive(Component, Clone, Copy)]
pub struct ChestStore(pub [Option<Stack>; CHEST_SLOTS]);

/// Окно крафта просит сделать рецепт номер N.
#[derive(Message, Clone, Copy, Debug)]
pub struct CraftRequest(pub usize);

/// Что рядом с игроком (обновляется каждый кадр).
#[derive(Resource, Default)]
pub struct Near {
    pub workbench: bool,
    pub furnace: Option<Entity>,
    /// Станция, открытая по E: пока окно открыто, видны только её рецепты (и ручные),
    /// даже если рядом стоит и другая (раньше у верстака с печью было всё вперемешку).
    pub opened: Option<(Entity, Station)>,
}

impl Near {
    pub fn has(&self, s: Station) -> bool {
        match s {
            // В открытой печи только плавка: ни ручного крафта, ни верстака (даже если он рядом).
            Station::Hand => !matches!(self.opened, Some((_, Station::Furnace))),
            Station::Workbench => self.workbench && !matches!(self.opened, Some((_, Station::Furnace))),
            Station::Furnace => self.furnace.is_some(),
        }
    }
}

/// Постройки для лучей (чтобы кирка не копала землю сквозь печь).
#[derive(Resource, Default)]
pub struct Blockers(pub Vec<(Vec3, f32)>);

impl Blockers {
    /// Расстояние по лучу до ближайшей постройки (шар вокруг её середины).
    pub fn ray(&self, origin: Vec3, dir: Vec3, reach: f32) -> Option<f32> {
        self.0
            .iter()
            .filter_map(|(c, r)| {
                let t = (*c - origin).dot(dir);
                let d = (*c - origin - dir * t).length();
                (t > 0.0 && t < reach + r && d < *r).then_some(t)
            })
            .min_by(|a, b| a.total_cmp(b))
    }
}

#[derive(Resource)]
pub struct PlacedAssets {
    bench: Handle<Mesh>,
    irradiator: Handle<Mesh>,
    shop: Handle<Mesh>,
    record_player: Handle<Mesh>,
    projector: Handle<Mesh>,
    furnace: Handle<Mesh>,
    chest: Handle<Mesh>,
    shelf: Handle<Mesh>,
    torch: Handle<Mesh>,
    /// Картина: на полу (0) и на стене (1).
    pictures: [Handle<Mesh>; 2],
    campfire: Handle<Mesh>,
    /// Фонарь: корпус, ядро, точка света — стоячий и подвесной.
    lamps: [(Handle<Mesh>, Handle<Mesh>, Vec3); 2],
    anvil: Handle<Mesh>,
    support: Handle<Mesh>,
    fire: Vec<Handle<Mesh>>,
    /// Шейдер построек: все поставленные модели гладкие (`Geo`), узор материала по цвету вершин.
    mat: Handle<crate::structures::StructureMat>,
    fire_mat: Handle<StandardMaterial>,
    ember: Handle<Mesh>,
    ember_mat: Handle<StandardMaterial>,
}

pub struct CraftPlugin;

impl Plugin for CraftPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CraftLog>();
        app.init_resource::<Near>()
            .init_resource::<pins::Pins>()
            .init_resource::<Blockers>()
            .add_message::<SpawnPlaced>()
            .add_message::<CraftRequest>()
            .add_systems(Startup, (setup, pins::spawn))
            .add_systems(
                Update,
                (
                    (restore, near).chain(),
                    (note_tools.run_if(crate::menu::playing), sync_log).chain(),
                    aim.in_set(Aiming),
                    (place, station_ghost, use_station.after(crate::inventory::toggle), hit_station, do_craft)
                        .after(Aiming)
                        .run_if(crate::menu::playing),
                    furnaces,
                    ring::update.after(crate::inventory::ui::panel_clicks).before(chest_sync),
                    chest_sync,
                    embers,
                    commands_in,
                    ui::spawn,
                    ui::draw,
                    ui::scroll,
                    ui::scrollbar,
                    ui::match_height,
                    ui::clicks.run_if(crate::menu::playing),
                    (art::update, art::gauge, chest_cmd, stack_cmd, pins::draw, pins::command),
                    (drop_chests, shelves).chain().after(hit_station),
                ),
            )
            .add_message::<ChestGone>();
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut smats: ResMut<Assets<crate::structures::StructureMat>>,
) {
    let lamps = [crate::camp::models::lantern_standing(), crate::camp::models::lantern_hanging(LAMP_CHAIN)].map(|(b, g, l)| (meshes.add(b), meshes.add(g), l));
    commands.insert_resource(PlacedAssets {
        lamps,
        bench: meshes.add(models::placed(Item::Workbench)),
        furnace: meshes.add(models::placed(Item::Furnace)),
        anvil: meshes.add(models::placed(Item::Anvil)),
        irradiator: meshes.add(models::placed(Item::Irradiator)),
        shop: meshes.add(models::placed(Item::TradingMachine)),
        record_player: meshes.add(models::placed(Item::RecordPlayer)),
        projector: meshes.add(crate::structures::holo::capsule().build()),
        chest: meshes.add(crate::camp::models::chest_mesh()),
        shelf: meshes.add(crate::camp::models::chest_shelf()),
        torch: meshes.add(crate::qol::torch::stick_mesh()),
        pictures: [meshes.add(crate::picture::body(false)), meshes.add(crate::picture::body(true))],
        campfire: meshes.add(crate::qol::campfire::mesh()),
        support: meshes.add(crate::camp::models::support(
            crate::camp::models::PLACED_SUPPORT_H,
            crate::camp::mine::HALF_W - 0.3,
        )),
        fire: (0..crate::camp::smooth::FIRE_FRAMES).map(|f| meshes.add(smooth::furnace_fire(f))).collect(),
        mat: crate::structures::new_material(&mut smats),
        fire_mat: materials.add(StandardMaterial {
            base_color: Color::WHITE,
            unlit: true,
            ..default()
        }),
        ember: meshes.add(Sphere::new(0.025).mesh().ico(1).unwrap_or_else(|_| Cuboid::new(0.045, 0.045, 0.045).into())),
        ember_mat: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.62, 0.18),
            emissive: LinearRgba::rgb(4.0, 1.6, 0.3),
            unlit: true,
            ..default()
        }),
    });
}

/// Поворот поставленного по сохранённому `yaw` (у факела и картины в нём ещё «на стене»).
pub fn placed_rotation(item: Item, yaw: f32) -> Quat {
    match item {
        Item::Torch => crate::qol::torch::rotation(yaw),
        Item::Picture => crate::picture::rotation(yaw),
        _ => Quat::from_rotation_y(yaw),
    }
}

/// `yaw` для сохранения и сети (обратное к `placed_rotation`).
pub fn saved_yaw(item: Item, rot: Quat) -> f32 {
    match item {
        Item::Torch => crate::qol::torch::saved_yaw(rot),
        Item::Picture => crate::picture::saved_yaw(rot),
        _ => rot.to_euler(EulerRot::YXZ).0,
    }
}

/// Радиус для столкновений и лучей.
fn radius(item: Item) -> f32 {
    match item {
        Item::Furnace => 0.62,
        Item::Chest => 0.68,
        Item::Lamp | Item::Torch | Item::Picture | Item::Projector => 0.3,
        Item::Anvil | Item::Campfire => 0.5,
        Item::Irradiator => 0.62,
        Item::TradingMachine => 0.55,
        Item::RecordPlayer => 0.45,
        Item::Support => 0.35,
        _ => 0.68,
    }
}

fn height(item: Item) -> f32 {
    match item {
        Item::Furnace => models::FURNACE.y as f32 * models::CELL,
        Item::Chest => crate::camp::models::CHEST_HEIGHT,
        Item::Lamp | Item::Torch => 0.7,
        Item::Picture => 0.6,
        Item::Projector => 0.25,
        Item::Campfire => crate::qol::campfire::HEIGHT,
        Item::Anvil => models::ANVIL.y as f32 * models::CELL,
        Item::Irradiator => crate::cabinet::HEIGHT,
        Item::TradingMachine => crate::cabinet::HEIGHT,
        Item::RecordPlayer => 0.75,
        // Луч к середине крепи (между столбами) — чтобы снять её топором.
        Item::Support => 2.4,
        _ => models::BENCH.y as f32 * models::CELL,
    }
}

fn spawn_placed(commands: &mut Commands, assets: &PlacedAssets, obstacles: &mut Obstacles, mut s: SpawnPlaced) {
    // Старые сохранения: вещь утонула в столе беседки — поднять на столешницу.
    if let Some(t) = crate::camp::table_under(s.at)
        && s.item.station()
        && !matches!(s.item, Item::Lamp | Item::Torch | Item::Picture | Item::Support)
        && s.at.y < t - 0.1
    {
        s.at = crate::camp::table_fit(s.at, radius(s.item)).0.with_y(t);
    }
    let r = radius(s.item);
    // Постройка мешает только на своей высоте (в шахте — не тем, кто наверху, и наоборот).
    // Крепь стоит столбами по краям хода: середина свободна.
    // Стоящая на другой постройке не должна мешать тем, кто ниже.
    let raised = s.at.y > crate::camp::mine::ground(s.at + Vec3::Y * 0.1) + 0.3;
    let below = s.at.y - if s.item == Item::Chest || raised { 0.3 } else { 1.5 };
    let obstacle = if matches!(s.item, Item::Support | Item::Lamp | Item::Torch | Item::Picture | Item::Projector) {
        obstacles.add_circle_from(s.at.xz(), 0.0, below)
    } else {
        obstacles.add_furniture(s.at.xz(), r * 0.85, below, s.at.y + height(s.item))
    };
    let furnace = s.item == Item::Furnace;
    // Фонарь под потолком (свод, крыша, блок) — висит на цепочке.
    let hanging = s.item == Item::Lamp && lamp_hangs(s.at);
    let mesh = match s.item {
        Item::Furnace => assets.furnace.clone(),
        Item::Chest => assets.chest.clone(),
        Item::Lamp => assets.lamps[usize::from(hanging)].0.clone(),
        Item::Torch => assets.torch.clone(),
        Item::Campfire => assets.campfire.clone(),
        Item::Anvil => assets.anvil.clone(),
        Item::Irradiator => assets.irradiator.clone(),
        Item::TradingMachine => assets.shop.clone(),
        Item::RecordPlayer => assets.record_player.clone(),
        Item::Support => assets.support.clone(),
        Item::Projector => assets.projector.clone(),
        Item::Picture => assets.pictures[usize::from(crate::picture::on_wall(s.yaw))].clone(),
        _ => assets.bench.clone(),
    };
    let mut e = commands.spawn((
        Placed {
            item: s.item,
            obstacle,
        },
        Mesh3d(mesh),
        MeshMaterial3d(assets.mat.clone()),
        Transform::from_translation(s.at).with_rotation(placed_rotation(s.item, s.yaw)),
        Visibility::Visible,
    ));
    if s.item == Item::Chest {
        e.insert(ChestStore(s.store.unwrap_or([None; CHEST_SLOTS])));
    }
    if s.item == Item::Irradiator {
        e.insert(crate::irradiator::Chamber::from_store(s.store));
    }
    if s.item == Item::RecordPlayer {
        e.insert(crate::records::Turntable::from_store(s.store));
    }
    if s.item == Item::Projector {
        // Что внутри, хранится как стопка в первой клетке: так оно и сохраняется, и идёт по сети.
        e.insert((crate::structures::holo::from_store(s.store), ChestStore(s.store.unwrap_or([None; CHEST_SLOTS]))));
    }
    if hanging {
        e.insert(crate::qol::lamp_swing::Swing::default());
    }
    if s.item == Item::Lamp {
        let (_, glow, at) = &assets.lamps[usize::from(hanging)];
        e.with_children(|c| {
            c.spawn((Mesh3d(glow.clone()), MeshMaterial3d(assets.fire_mat.clone()), NotShadowCaster));
            c.spawn((
                PointLight { color: Color::srgb(1.0, 0.74, 0.40), intensity: 14_000.0, range: 11.0, shadow_maps_enabled: false, ..default() },
                Transform::from_translation(*at),
            ));
        });
    }
    if furnace {
        // Для снимков: печь сразу горит (`DREAMORE_FIRE=1`, как у костра).
        let lit = crate::shot::active() && std::env::var_os("DREAMORE_FIRE").is_some();
        e.insert(Furnace { remote_lit: lit, ..default() });
        e.with_children(|c| {
            c.spawn((
                FireMesh,
                Mesh3d(assets.fire[0].clone()),
                MeshMaterial3d(assets.fire_mat.clone()),
                Transform::IDENTITY,
                Visibility::Hidden,
                NotShadowCaster,
            ));
            c.spawn((
                FireLight,
                PointLight {
                    color: Color::srgb(1.0, 0.58, 0.22),
                    intensity: 0.0,
                    range: 4.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(models::chamber_local()),
            ));
        });
    }
}

/// Убрать постройку без выдачи предмета.
/// Опустить поставленное (сундук из сломанной вагонетки) на высоту `y`.
pub fn lower(obstacles: &mut Obstacles, p: &mut Placed, tf: &mut Transform, y: f32) {
    obstacles.remove(p.obstacle, tf.translation.xz());
    tf.translation.y = y;
    p.obstacle = obstacles.add_furniture(tf.translation.xz(), radius(p.item) * 0.85, y - 0.3, y + height(p.item));
}

pub fn remove_placed(commands: &mut Commands, obstacles: &mut Obstacles, e: Entity, p: &Placed, at: Vec3) {
    obstacles.remove(p.obstacle, at.xz());
    commands.entity(e).despawn();
}

fn restore(
    mut commands: Commands,
    mut msgs: MessageReader<SpawnPlaced>,
    assets: Res<PlacedAssets>,
    mut obstacles: ResMut<Obstacles>,
    placed: Query<(&Placed, &Transform)>,
) {
    // Второй такой же на том же месте не ставится. В сети сундук постройки выдавали оба игрока,
    // и полный двойник хоста снова и снова наполнял опустошённый (правки 2026-12-19).
    let mut fresh: Vec<(Item, Vec3)> = Vec::new();
    let same = |a: (Item, Vec3), b: (Item, Vec3)| a.0 == b.0 && a.1.distance_squared(b.1) < 0.02 * 0.02;
    for m in msgs.read() {
        let new = (m.item, m.at);
        if placed.iter().any(|(p, tf)| same((p.item, tf.translation), new)) || fresh.iter().any(|f| same(*f, new)) {
            continue;
        }
        fresh.push(new);
        spawn_placed(&mut commands, &assets, &mut obstacles, *m);
    }
}

/// Что рядом и где постройки (для лучей).
fn near(
    player: Query<&Transform, With<Player>>,
    placed: Query<(Entity, &Placed, &Transform)>,
    mut near: ResMut<Near>,
    mut blockers: ResMut<Blockers>,
    capsules: Query<&GlobalTransform, With<crate::structures::holo::Projector>>,
    ui: Res<InventoryUi>,
) {
    if !ui.open {
        near.opened = None;
    }
    blockers.0.clear();
    for (_, p, tf) in &placed {
        if !matches!(p.item, Item::Support | Item::Lamp | Item::Torch | Item::Picture | Item::Projector) {
            blockers.0.push((tf.translation + Vec3::Y * height(p.item) * 0.5, radius(p.item)));
        }
    }
    // Капсулы голограмм (и в руинах): кирка снимает их, а не копает пол.
    blockers.0.extend(capsules.iter().map(|tf| (tf.translation() + crate::structures::holo::MIDDLE, crate::structures::holo::RADIUS)));
    let Ok(ptf) = player.single() else {
        return;
    };
    let me = ptf.translation;
    near.workbench = false;
    near.furnace = None;
    let mut best = f32::MAX;
    for (e, p, tf) in &placed {
        let d = tf.translation.distance(me);
        if d > NEAR {
            continue;
        }
        match p.item {
            Item::Workbench => near.workbench = true,
            Item::Chest | Item::Support | Item::Anvil | Item::Lamp | Item::Torch | Item::Campfire | Item::Irradiator | Item::TradingMachine | Item::RecordPlayer | Item::Picture | Item::Projector => {}
            _ if d < best => {
                best = d;
                near.furnace = Some(e);
            }
            _ => {}
        }
    }
    match near.opened {
        Some((_, Station::Workbench)) => near.furnace = None,
        Some((e, Station::Furnace)) if placed.contains(e) => {
            near.workbench = false;
            near.furnace = Some(e);
        }
        _ => {}
    }
}

/// Шаг стопки: сундук и полка над ним. Больше `STACK_MAX` друг на друга не ставится.
const CHEST_STEP: f32 = crate::camp::models::CHEST_HEIGHT + models::CELL;
const STACK_MAX: u32 = 3;

type ChestColumns<'w, 's> = Query<'w, 's, (Entity, &'static Placed, &'static Transform, &'static bevy::camera::primitives::Aabb)>;

/// Можно ставить друг на друга (крепь и фонарь — нет).
fn stacks(item: Item) -> bool {
    item.station() && !matches!(item, Item::Support | Item::Lamp | Item::Torch | Item::Campfire | Item::RecordPlayer)
}

/// Насколько `up` выше `low`, если стоит на нём: между сундуками ещё полка.
fn step(low: Item, up: Item) -> f32 {
    if low == Item::Chest && up == Item::Chest { CHEST_STEP } else { height(low) }
}

/// Постройка `up` стоит прямо на `low`.
fn on_top(up: (Item, Vec3), low: (Item, Vec3)) -> bool {
    stacks(up.0) && stacks(low.0) && up.1.xz().distance(low.1.xz()) < 0.1 && (up.1.y - low.1.y - step(low.0, up.0)).abs() < 0.2
}

/// Кто стоит на `low`, снизу вверх.
fn above(all: &[(Entity, Item, Vec3)], low: (Item, Vec3)) -> Vec<(Entity, Item, Vec3)> {
    let mut out: Vec<(Entity, Item, Vec3)> = Vec::new();
    let mut cur = low;
    while let Some(up) = all.iter().find(|u| on_top((u.1, u.2), cur)) {
        cur = (up.1, up.2);
        out.push(*up);
    }
    out
}

/// Полка под верхним сундуком (ребёнок сундука).
#[derive(Component)]
struct Shelf;

/// Постройку забрали: кто стоял на ней — опускается (вещи внутри на месте).
#[derive(Message)]
struct ChestGone(Item, Vec3);

fn drop_chests(mut gone: MessageReader<ChestGone>, mut q: Query<(Entity, &mut Placed, &mut Transform)>, mut obstacles: ResMut<Obstacles>) {
    for ChestGone(item, at) in gone.read() {
        let all: Vec<_> = q.iter().map(|(e, p, tf)| (e, p.item, tf.translation)).collect();
        // На что опустятся: то, что стояло под убранной, или её место.
        let mut under = all.iter().find(|l| on_top((*item, *at), (l.1, l.2))).map(|l| (l.1, l.2));
        for (e, it, _) in above(&all, (*item, *at)) {
            let y = under.map_or(at.y, |(u, p)| p.y + step(u, it));
            let Ok((_, mut p, mut tf)) = q.get_mut(e) else { continue };
            obstacles.remove(p.obstacle, tf.translation.xz());
            tf.translation.y = y;
            under = Some((it, tf.translation));
            p.obstacle = obstacles.add_furniture(tf.translation.xz(), radius(it) * 0.85, y - 0.3, y + height(it));
        }
    }
}

/// Полка есть ровно у тех сундуков, под которыми стоит другой (и после загрузки).
fn shelves(
    mut commands: Commands,
    assets: Res<PlacedAssets>,
    q: Query<(Entity, &Placed, Ref<Transform>)>,
    mut left: RemovedComponents<Placed>,
    old: Query<(Entity, &ChildOf), With<Shelf>>,
) {
    if left.read().count() == 0 && !q.iter().any(|(_, p, tf)| p.item == Item::Chest && tf.is_changed()) {
        return;
    }
    let all: Vec<Vec3> = q.iter().filter(|c| c.1.item == Item::Chest).map(|c| c.2.translation).collect();
    for (e, p, tf) in &q {
        if p.item != Item::Chest {
            continue;
        }
        let need = all.iter().any(|low| on_top((Item::Chest, tf.translation), (Item::Chest, *low)));
        let has = old.iter().find(|(_, c)| c.parent() == e).map(|s| s.0);
        match (need, has) {
            (true, None) => {
                commands.entity(e).with_child((Shelf, Mesh3d(assets.shelf.clone()), MeshMaterial3d(assets.mat.clone()), Transform::default()));
            }
            (false, Some(s)) => commands.entity(s).despawn(),
            _ => {}
        }
    }
}

/// Фонарь висит, если прямо над ним потолок: свод шахты, крыша беседки или блок.
pub fn lamp_hangs(at: Vec3) -> bool {
    use crate::camp::mine;
    crate::building::grid::ray(at - Vec3::Y * 0.02, Vec3::Y, 0.3).is_some()
        || (at.y < mine::MINE_TOP && mine::ceiling_hit(at - Vec3::Y * 0.3, 0.6).is_some())
        || crate::camp::gazebo_ceiling(at).is_some_and(|c| c - at.y < 0.3)
}

/// Куда встанет фонарь (просьба 2026-12-04): смотришь вверх — вешается под потолок
/// (свод, крыша беседки, низ блока), на постройку (верстак, печь, сундук…) — ставится на неё,
/// иначе — на пол перед собой.
fn lamp_spot(cam: &GlobalTransform, stations: &ChestColumns) -> Result<Vec3, &'static str> {
    use crate::camp::mine;
    let (o, dir) = (cam.translation(), cam.forward().as_vec3());
    let underground = o.y < mine::MINE_TOP;
    // На постройку под прицелом.
    if let Some((d, tf, item)) = stations
        .iter()
        .filter(|(_, p, ..)| !matches!(p.item, Item::Lamp | Item::Torch | Item::Support | Item::Campfire | Item::Picture | Item::Projector))
        .filter_map(|(_, p, tf, b)| box_hit(cam, tf, b).map(|d| (d, tf, p.item)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        && d < 4.5
    {
        let hit = o + dir * d;
        let top = tf.translation.y + height(item);
        return Ok(Vec3::new(hit.x, top, hit.z));
    }
    // Вверх: под потолок.
    if dir.y > 0.3 {
        let block = crate::building::grid::ray(o, dir, 4.5).filter(|h| h.normal.y < -0.5).map(|h| h.point);
        let mut t = 0.3;
        let mut roof = None;
        while t < 4.5 && block.is_none() {
            let q = o + dir * t;
            let c = if underground { mine::solid(q).then_some(q.y) } else { crate::camp::gazebo_ceiling(q).filter(|c| q.y >= *c) };
            if let Some(c) = c {
                roof = Some(Vec3::new(q.x, c, q.z));
                break;
            }
            t += 0.05;
        }
        return match block.or(roof) {
            Some(p) => Ok(p - Vec3::Y * 0.05),
            None => Err("Над головой не за что зацепить"),
        };
    }
    // На пол.
    let mut t = 0.5;
    while t < 4.5 {
        let q = o + dir * t;
        if let Some(w) = crate::building::grid::ray(o, dir, t).filter(|w| w.normal.y > 0.5) {
            return Ok(w.point);
        }
        let g = mine::ground(q);
        if q.y < g {
            if !underground && g < WATER_Y + 0.05 {
                return Err("Фонарь — только на суше");
            }
            return Ok(q.with_y(g));
        }
        t += 0.05;
    }
    Err("Слишком далеко")
}

/// Куда встанет постройка в стопку на ту, на которую смотрят (`None` — смотрят не на стопку).
/// Без Shift ставить сверху нельзя: подсказка в `Err`.
fn stack_spot(cam: &GlobalTransform, item: Item, chests: &ChestColumns, shift: bool) -> Option<Result<(Vec3, f32), String>> {
    if !stacks(item) {
        return None;
    }
    let (_, low, low_tf) = chests
        .iter()
        .filter(|(_, p, ..)| stacks(p.item))
        .filter_map(|(_, p, tf, b)| box_hit(cam, tf, b).map(|d| (d, p.item, *tf)))
        .min_by(|a, b| a.0.total_cmp(&b.0))?;
    // Смотрит на постройку: с Shift новая встаёт на верх этой стопки.
    if !shift {
        return Some(Err("Shift + ПКМ — поставить сверху".into()));
    }
    let all: Vec<_> = chests.iter().map(|(e, p, tf, _)| (e, p.item, tf.translation)).collect();
    let mut top = (low, low_tf.translation);
    let up = above(&all, top);
    if let Some(u) = up.last() {
        top = (u.1, u.2);
    }
    let mut count = 1 + up.len() as u32;
    let mut bottom = (low, low_tf.translation);
    while let Some(d) = all.iter().find(|d| on_top(bottom, (d.1, d.2))) {
        bottom = (d.1, d.2);
        count += 1;
    }
    let at = top.1 + Vec3::Y * step(top.0, item);
    let roof = if at.y < crate::camp::mine::MINE_TOP { Some(crate::camp::mine::ceiling(at)) } else { crate::camp::gazebo_ceiling(at) };
    if count >= STACK_MAX || roof.is_some_and(|r| at.y + height(item) > r) {
        return Some(Err("Выше не поставить".into()));
    }
    let mut yaw = low_tf.rotation.to_euler(EulerRot::YXZ).0;
    // У сундука лицо на −Z, у остальных на +Z.
    if (low == Item::Chest) != (item == Item::Chest) {
        yaw += std::f32::consts::PI;
    }
    Some(Ok((at, yaw)))
}

/// Куда встанет постройка из руки (точка и поворот) или почему нельзя. Общее для установки и
/// бирюзового призрака (`building::ghost`), чтобы призрак показывал ровно то место.
pub fn station_spot(cam: &GlobalTransform, item: Item, chests: &ChestColumns, shift: bool) -> Result<(Vec3, f32), String> {
    if let Some(r) = stack_spot(cam, item, chests, shift) {
        return r;
    }
    if item == Item::Lamp {
        return lamp_spot(cam, chests).map(|at| (at, 0.0)).map_err(String::from);
    }
    if item == Item::Torch {
        return crate::qol::torch::spot(cam).map_err(String::from);
    }
    if item == Item::Picture
        && let Some(w) = crate::picture::wall_spot(cam)
    {
        return Ok(w);
    }
    // Картина не утоплена в землю, как тяжёлые постройки: стоит на подпорке.
    let lift = if item == Item::Picture { 0.055 } else { 0.0 };
    ground_spot(cam, item).map(|(at, yaw)| (at + Vec3::Y * lift, yaw))
}

/// Постройка на землю (или пол шахты) перед собой, лицом к себе.
fn ground_spot(cam: &GlobalTransform, item: Item) -> Result<(Vec3, f32), String> {
    let o = cam.translation();
    let dir = cam.forward().as_vec3();
    // Точка на земле по взгляду, иначе в 1,8 м перед собой.
    let mut at = None;
    let mut t = 0.5;
    let wall = crate::building::grid::ray(o, dir, 4.5);
    while t < 4.5 {
        let q = o + dir * t;
        // Бок блока: ставим перед ним.
        if let Some(w) = wall.filter(|w| w.t <= t && w.normal.y == 0.0) {
            at = Some(w.point + w.normal * (radius(item) + 0.05));
            break;
        }
        if q.y < crate::camp::mine::ground(q) || crate::camp::table_under(q).is_some_and(|t| q.y < t) {
            at = Some(q);
            break;
        }
        t += 0.05;
    }
    let flat = dir.with_y(0.0).normalize_or(Vec3::NEG_Z);
    let mut at = at.unwrap_or(o + flat * 1.8);
    // Не вплотную к себе: постройка не должна встать в игрока.
    let to_me = (o - at).with_y(0.0);
    if to_me.length() < radius(item) + 0.5 {
        at = o.with_y(at.y) - to_me.normalize_or(-flat) * (radius(item) + 0.5);
    }
    let underground = o.y < crate::camp::mine::MINE_TOP;
    let at = if underground { at.with_y(at.y.max(o.y - 1.0)) } else { at };
    // Стол беседки: вещь встаёт на столешницу целиком или рядом, а не внутрь (правка 2026-12-16).
    let (at, table) = crate::camp::table_fit(at, radius(item));
    let ground = table.unwrap_or_else(|| crate::camp::mine::ground(at));
    if !underground && ground < WATER_Y + 0.05 {
        return Err(format!("{} — только на суше", item.name()));
    }
    let half = Vec3::new(radius(item) * 0.7, 0.0, radius(item) * 0.7);
    let foot = at.with_y(ground);
    if crate::building::grid::overlaps(foot - half + Vec3::Y * 0.1, foot + half + Vec3::Y * height(item)) {
        return Err("Здесь мешают блоки".into());
    }
    let to = (o - at).with_y(0.0);
    let mut yaw = to.x.atan2(to.z);
    if item == Item::Chest {
        // Замок у сундука на −Z: повернуть его к игроку.
        yaw += std::f32::consts::PI;
    }
    if underground {
        use crate::camp::mine;
        if mine::solid(at.with_y(ground + 0.6)) {
            return Err("Там камень".into());
        }
        // Крепь встаёт поперёк взгляда: смотришь вдоль хода — рама его перегораживает.
        if item == Item::Support {
            let f = dir.with_y(0.0).normalize_or(Vec3::NEG_Z);
            yaw = f.x.atan2(f.z);
        }
    } else if item == Item::Support {
        return Err("Крепь ставят в шахте".into());
    }
    // Чуть утопить в землю: на склоне не должно быть щели снизу. Стол ровный.
    let sink = if table.is_some() || item == Item::Projector { 0.0 } else { 0.06 };
    Ok((Vec3::new(at.x, ground - sink, at.z), yaw))
}

/// Бирюзовый призрак станции в руке: коробка её размера ровно там, куда она встанет по ПКМ
/// (тот же материал, что у призрака блоков). Нельзя поставить — призрак не показывается.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn station_ghost(
    keys: Res<ButtonInput<KeyCode>>,
    captured: Res<MouseCaptured>,
    ui: Res<InventoryUi>,
    chat: Res<crate::chat::ChatState>,
    inv: Res<Inventory>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    chests: ChestColumns,
    ghosts: Option<Res<crate::building::ghost::GhostAssets>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut cache: Local<bevy::platform::collections::HashMap<Item, Handle<Mesh>>>,
    // Без `Placed`: иначе запрос пересекается с `chests` по Transform и система падает при запуске.
    mut ghost: Query<(&mut Mesh3d, &mut MeshMaterial3d<crate::building::ghost::GhostMaterial>, &mut Transform, &mut Visibility), (With<crate::building::ghost::StationGhost>, Without<Placed>)>,
) {
    let Ok((mut mesh, mut mat, mut tf, mut vis)) = ghost.single_mut() else { return };
    let item = inv.held().filter(|i| i.placeable()).or_else(|| inv.off_active().map(|s| s.item).filter(|i| i.placeable()));
    let (Some(item), Ok(cam), Some(ghosts)) = (item, camera.single(), ghosts) else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    if !captured.0 || ui.open || chat.open {
        vis.set_if_neq(Visibility::Hidden);
        return;
    }
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let Ok((at, yaw)) = station_spot(cam, item, &chests, shift) else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    let h = cache
        .entry(item)
        .or_insert_with(|| {
            let r = radius(item) * 0.75;
            meshes.add(crate::building::shapes::ghost_box(Vec3::new(-r, 0.0, -r), Vec3::new(r, height(item), r)))
        })
        .clone();
    if mesh.0 != h {
        mesh.0 = h;
    }
    if mat.0 != ghosts.good {
        mat.0 = ghosts.good.clone();
    }
    *tf = Transform::from_translation(at).with_rotation(Quat::from_rotation_y(yaw));
    vis.set_if_neq(Visibility::Visible);
}

/// Постройка в руке, ПКМ — поставить на землю перед собой лицом к себе.
#[allow(clippy::too_many_arguments)]
fn place(
    mut commands: Commands,
    (mouse, keys, settings): (Res<ButtonInput<MouseButton>>, Res<ButtonInput<KeyCode>>, Res<crate::save::Settings>),
    captured: Res<MouseCaptured>,
    ui: Res<InventoryUi>,
    chat: Res<crate::chat::ChatState>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    chests: ChestColumns,
    assets: Res<PlacedAssets>,
    (mut inv, mut notice, mut obstacles): (ResMut<Inventory>, ResMut<Notice>, ResMut<Obstacles>),
    (rules, mut editor): (Res<crate::rules::Rules>, ResMut<crate::structures::holo::Editor>),
) {
    // ЛКМ ставит из главной руки, клавиша второй руки — из второй.
    let off = keys.just_pressed(settings.key_offuse);
    if !(off || mouse.just_pressed(MouseButton::Right)) || !captured.0 || ui.open || chat.open {
        return;
    }
    let (hand, held) = if off { (crate::inventory::OFF, inv.off_active().map(|s| s.item)) } else { (inv.selected, inv.held()) };
    let Some(item) = held.filter(|i| i.placeable()) else {
        return;
    };
    let Ok(cam) = camera.single() else {
        return;
    };
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    match station_spot(cam, item, &chests, shift) {
        Ok((at, yaw)) => {
            let parts = if off { inv.off_active() } else { inv.held_stack() }.map_or([0; 3], |s| s.mods.parts);
            // Пустая капсула: сначала спросить, что в ней будет.
            if item == Item::Projector && crate::structures::holo::needs_text(parts) {
                editor.begin(at, yaw, hand);
                return;
            }
            let store = (item == Item::Projector).then(|| crate::structures::holo::store(parts));
            // В креативе вещи не кончаются.
            if rules.creative() || inv.use_one(hand) {
                if item == Item::Anvil {
                    crate::sound::play_at(crate::sound::SfxId::AnvilPlace, at);
                }
                spawn_placed(&mut commands, &assets, &mut obstacles, SpawnPlaced { item, at, yaw, store });
            }
        }
        Err(e) => notice.0 = Some(e),
    }
}

/// Луч взгляда по коробке модели (Aabb меша в осях постройки, чуть шире): попадание — только
/// когда смотришь прямо на постройку, по любому её краю. Раньше был шар вокруг середины:
/// по краю верстака E не срабатывал, а рядом с ним — срабатывал.
pub fn box_hit(cam: &GlobalTransform, tf: &Transform, aabb: &bevy::camera::primitives::Aabb) -> Option<f32> {
    let inv = tf.to_matrix().inverse();
    let o = inv.transform_point3(cam.translation());
    let d = inv.transform_vector3(cam.forward().as_vec3());
    let pad = Vec3::splat(0.04);
    let (lo, hi) = (Vec3::from(aabb.min()) - pad, Vec3::from(aabb.max()) + pad);
    let (mut t0, mut t1) = (0.0f32, crate::drops::REACH + 0.5);
    for k in 0..3 {
        if d[k].abs() < 1e-6 {
            if o[k] < lo[k] || o[k] > hi[k] {
                return None;
            }
            continue;
        }
        let (a, b) = ((lo[k] - o[k]) / d[k], (hi[k] - o[k]) / d[k]);
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
        if t0 > t1 {
            return None;
        }
    }
    Some(t0)
}

type AimQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Placed,
        &'static Transform,
        Option<&'static Furnace>,
        Option<&'static bevy::camera::primitives::Aabb>,
        Option<&'static crate::qol::campfire::Campfire>,
        Option<&'static crate::records::Turntable>,
    ),
>;

fn aim(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    placed: AimQuery,
    inv: Res<Inventory>,
    mut interact: ResMut<Interact>,
) {
    let Ok(cam) = camera.single() else {
        return;
    };
    for (e, p, tf, furnace, aabb, fire, table) in &placed {
        // Подсказку капсулы пишет `holo::aim`.
        if p.item == Item::Projector {
            continue;
        }
        let c = tf.translation + Vec3::Y * height(p.item) * 0.5;
        let hit = match aabb {
            Some(b) if p.item != Item::Support => box_hit(cam, tf, b),
            _ => ray_hit(cam, c, radius(p.item)),
        };
        if let Some(d) = hit {
            let text = match furnace {
                Some(f) if !f.jobs.is_empty() => {
                    let n: u32 = f.jobs.iter().map(|j| j.1).sum();
                    format!("[E] Печь: плавится {n} шт.")
                }
                Some(_) => "[E] Печь — плавка".into(),
                None if table.is_some() => table.map(|t| crate::records::prompt(t, inv.held())).unwrap_or_default(),
                None if fire.is_some() => fire.map(|f| crate::qol::campfire::prompt(f, inv.held())).unwrap_or_default(),
                None if p.item == Item::Chest => "[E] Сундук".into(),
                None if p.item == Item::Anvil => "[E] Наковальня".into(),
                None if p.item == Item::Irradiator => "[E] Облучатель — терминал".into(),
                None if p.item == Item::TradingMachine => "[E] Торговый автомат".into(),
                None if p.item == Item::Lamp => "[E] Взять фонарь".into(),
                None if p.item == Item::Torch => "[E] Взять факел".into(),
                None if p.item == Item::Picture => "[E] Взять картину".into(),
                None if p.item == Item::Support => "Крепь держит потолок".into(),
                None => "[E] Верстак — крафт".into(),
            };
            interact.offer(e, d, text);
        }
    }
}

/// E по постройке — открыть окно инвентаря с крафтом.
#[allow(clippy::too_many_arguments)]
fn use_station(
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<Interact>,
    placed: Query<(&Placed, Option<&ChestStore>, &Transform)>,
    (mut commands, mut taken, mut obstacles, mut fires, mut tables): (
        Commands,
        MessageWriter<Gain>,
        ResMut<Obstacles>,
        MessageWriter<crate::qol::campfire::UseFire>,
        MessageWriter<crate::records::UseTurntable>,
    ),
    chat: Res<crate::chat::ChatState>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<Inventory>,
    mut chest: ResMut<ChestView>,
    mut books: ResMut<crate::books::Books>,
    mut was_open: Local<bool>,
    mut view: ResMut<crate::station_view::StationView>,
    mut near: ResMut<Near>,
) {
    // Идёт после inventory::toggle. Окно было открыто в прошлом кадре — значит, этот E его закрыл,
    // открывать станцию заново нельзя (иначе окно не закрывалось, пока смотришь на станцию).
    let before = std::mem::replace(&mut *was_open, ui.open);
    if !keys.just_pressed(KeyCode::KeyE) || before || ui.open || chat.open {
        return;
    }
    let Some(e) = interact.target else {
        return;
    };
    let Ok((p, store, p_tf)) = placed.get(e) else {
        return;
    };
    if matches!(p.item, Item::Support | Item::Projector) {
        return;
    }
    if matches!(p.item, Item::Lamp | Item::Torch | Item::Picture) {
        taken.write(Gain { item: p.item, count: 1, at: p_tf.translation, wear: 0, mods: None });
        obstacles.remove(p.obstacle, p_tf.translation.xz());
        commands.entity(e).despawn();
        return;
    }
    if p.item == Item::Campfire {
        books.station = false;
        fires.write(crate::qol::campfire::UseFire(e));
        return;
    }
    if p.item == Item::RecordPlayer {
        tables.write(crate::records::UseTurntable(e));
        return;
    }
    // Терминалы: сначала камера подходит к экрану (`station_view`), окно — в конце подхода.
    if matches!(p.item, Item::Irradiator | Item::TradingMachine) {
        view.begin(e);
        return;
    }
    // У верстака и печи крафт виден, даже если спрятан кнопкой.
    books.station = store.is_none() && p.item != Item::Anvil;
    near.opened = match p.item {
        Item::Workbench => Some((e, Station::Workbench)),
        _ if books.station => Some((e, Station::Furnace)),
        _ => None,
    };
    if p.item == Item::Anvil {
        chest.anvil_open = Some(e);
    }
    if let Some(store) = store {
        chest.open = Some(e);
        chest.slots = store.0;
    }
    crate::inventory::set_open(&mut ui, &mut inv, true);
}

/// Открытый сундук: содержимое окна пишется обратно каждый кадр; окно закрыли — сундук закрыт.
pub(crate) fn chest_sync(ui: Res<InventoryUi>, mut chest: ResMut<ChestView>, mut stores: Query<&mut ChestStore>) {
    let Some(e) = chest.open else {
        return;
    };
    match stores.get_mut(e) {
        Ok(mut s) => {
            if s.0 != chest.slots {
                s.0 = chest.slots;
            }
        }
        Err(_) => chest.open = None,
    }
    if !ui.open {
        chest.open = None;
    }
}

type StationQuery<'w, 's> =
    Query<'w, 's, (Entity, &'static Placed, &'static Transform, Option<&'static Furnace>, Option<&'static ChestStore>, Option<&'static bevy::camera::primitives::Aabb>, Option<&'static crate::qol::campfire::Campfire>, Option<&'static crate::irradiator::Chamber>)>;

/// Деревянная постройка: удар по ней — как по пальме. Печь и наковальня — как по камню.
fn wooden(item: Item) -> bool {
    matches!(item, Item::Workbench | Item::Chest | Item::Support | Item::RecordPlayer)
}

/// Постройка под прицелом ближе остального: рука бьёт по ней теми же ударами, что по дереву и камню
/// (идёт сразу после `mining::aim`).
pub fn station_aim(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    placed: ChestColumns,
    mut target: ResMut<crate::hands::AimTarget>,
    mut aim_hit: ResMut<crate::viewmodel::AimHit>,
) {
    let Ok(cam) = camera.single() else {
        return;
    };
    let (o, dir) = (cam.translation(), cam.forward().as_vec3());
    let limit = aim_hit.point.map_or(crate::drops::REACH, |q| q.distance(o));
    let best = placed
        .iter()
        // Крепь — рама: сквозь её середину бьют в камень.
        .filter(|(_, p, ..)| !matches!(p.item, Item::Lamp | Item::Torch | Item::Support | Item::Picture | Item::Projector))
        .filter_map(|(_, p, tf, b)| box_hit(cam, tf, b).map(|d| (d, p.item)))
        .filter(|h| h.0 < limit)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((d, item)) = best else {
        return;
    };
    use crate::viewmodel::{AimHit, TargetKind};
    let wood = wooden(item);
    let want = Some(if wood { crate::nature::Kind::Palm } else { crate::nature::Kind::Rock });
    if target.0 != want {
        target.0 = want;
    }
    *aim_hit = AimHit {
        kind: if wood { TargetKind::Tree } else { TargetKind::Rock },
        point: Some(o + dir * d),
        normal: Some(-dir.with_y(0.0).normalize_or(Vec3::NEG_Z)),
    };
}

/// Топор по верстаку, кирка по печи: один удар — постройка возвращается в инвентарь.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn hit_station(
    mut commands: Commands,
    mut strikes: MessageReader<Strike>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    placed: StationQuery,
    mut gone: MessageWriter<ChestGone>,
    mut obstacles: ResMut<Obstacles>,
    mut gain: MessageWriter<Gain>,
    tables: Query<&crate::records::Turntable>,
    (mut debris, mut materials, mut kick, lib, mut landed, time, rules): (
        ResMut<crate::mining::debris::DebrisAssets>,
        ResMut<Assets<StandardMaterial>>,
        ResMut<crate::player::ViewKick>,
        Res<crate::viewmodel::AnimLibrary>,
        MessageWriter<crate::viewmodel::bridge::StrikeLanded>,
        Res<Time>,
        Res<crate::rules::Rules>,
    ),
) {
    let Ok(cam) = camera.single() else {
        strikes.clear();
        return;
    };
    for s in strikes.read() {
        let mut best: Option<(Entity, f32)> = None;
        for (e, p, tf, _, _, aabb, _, _) in &placed {
            if matches!(p.item, Item::Lamp | Item::Torch | Item::Picture | Item::Projector) {
                continue;
            }
            let c = tf.translation + Vec3::Y * height(p.item) * 0.5;
            // Сундуки в стопке — по коробке, иначе удар доставался соседнему.
            let hit = match aabb {
                Some(b) if p.item == Item::Chest => box_hit(cam, tf, b),
                _ => ray_hit(cam, c, radius(p.item)),
            };
            if let Some(d) = hit
                && d < crate::drops::REACH + radius(p.item)
                && best.is_none_or(|b| d < b.1)
            {
                best = Some((e, d));
            }
        }
        let Some((e, dist)) = best else {
            continue;
        };
        // За стеной из блоков.
        if crate::building::grid::ray(cam.translation(), cam.forward().as_vec3(), dist).is_some() {
            continue;
        }
        let Ok((_, p, tf, furnace, store, _, fire, chamber)) = placed.get(e) else {
            continue;
        };
        let right = rules.creative() || matches!(
            (p.item, s.tool),
            (Item::Workbench | Item::Chest | Item::Support | Item::RecordPlayer, Tool::Axe) | (Item::Furnace | Item::Anvil | Item::Irradiator | Item::TradingMachine, Tool::Pickaxe | Tool::Hammer)
                | (Item::Campfire, Tool::Axe | Tool::Pickaxe | Tool::Hammer)
        );
        // Отдача, хитстоп и щепки — как от удара по дереву (печь и наковальня — как по камню).
        if right || p.item != Item::Support {
            use crate::viewmodel::viewmodel_anim::Material as M;
            let wood = wooden(p.item);
            landed.write(crate::viewmodel::bridge::StrikeLanded(if wood { M::Wood } else { M::Rock }));
            kick.power = lib.common.kick * if wood && s.tool == Tool::Axe { 0.75 } else { 1.0 };
            kick.side = 0.0;
            let dir = cam.forward().as_vec3();
            let mut rng = crate::mining::debris::Rng(0x51AB_77C1 ^ (time.elapsed_secs() * 1000.0) as u64);
            let colors = if wood {
                vec![[0.66, 0.46, 0.28], [0.40, 0.26, 0.15], [0.86, 0.68, 0.42]]
            } else {
                vec![[0.42, 0.43, 0.46], [0.60, 0.61, 0.64], [0.30, 0.30, 0.33]]
            };
            debris.burst(
                &mut commands,
                &mut materials,
                &mut rng,
                crate::mining::debris::Burst {
                    // Разломалась — щепки по всей постройке, нет — только у точки удара.
                    at: if right { tf.translation + Vec3::Y * height(p.item) * 0.5 } else { cam.translation() + dir * (dist - 0.05).max(0.2) },
                    spread: Vec3::splat(if right { 0.35 } else { 0.05 }),
                    count: if right { 20 } else { 4 },
                    colors,
                    size: (0.05, 0.12),
                    speed: 1.7,
                    up: 2.2,
                    push: -dir * 1.5,
                    life: 1.3,
                },
            );
        }
        // Крепь молча пропускает чужие удары (молот бьёт сквозь неё в камень, подсказка мешала).
        if !right && p.item == Item::Support {
            continue;
        }
        if !right {
            continue;
        }
        let at = tf.translation + Vec3::Y * 0.6;
        gain.write(Gain {
            item: p.item,
            count: 1,
            at,
            wear: 0,
            mods: None,
        });
        // Еда с решётки.
        for s in fire.iter().flat_map(|f| f.fire.slots.iter().flatten()) {
            gain.write(Gain { item: s.item, count: s.count, at, wear: s.wear, mods: Some(s.mods) });
        }
        // Пластинка из проигрывателя.
        if let Ok(Some(n)) = tables.get(e).map(|t| t.disc) {
            gain.write(Gain { item: Item::Record(n), count: 1, at, wear: 0, mods: None });
        }
        // Вещи из камеры Облучателя — в инвентарь.
        for s in chamber.iter().flat_map(|c| c.slots.iter().flatten()) {
            gain.write(Gain { item: s.item, count: s.count, at, wear: s.wear, mods: Some(s.mods) });
        }
        // Вещи из сундука — в инвентарь.
        if let Some(st) = store {
            for s in st.0.iter().flatten() {
                gain.write(Gain {
                    item: s.item,
                    count: s.count,
                    at,
                    wear: s.wear,
                    mods: Some(s.mods),
                });
            }
        }
        // Недоплавленное не пропадает: возвращается готовым.
        if let Some(f) = furnace {
            for (item, n) in &f.jobs {
                gain.write(Gain {
                    item: *item,
                    count: *n,
                    at,
                    wear: 0,
                    mods: None,
                });
            }
        }
        if stacks(p.item) {
            gone.write(ChestGone(p.item, tf.translation));
        }
        obstacles.remove(p.obstacle, tf.translation.xz());
        commands.entity(e).despawn();
    }
}

/// Сделать рецепт по клику в окне крафта.
#[allow(clippy::too_many_arguments)]
fn do_craft(
    mut reqs: MessageReader<CraftRequest>,
    near: Res<Near>,
    mut inv: ResMut<Inventory>,
    mut notice: ResMut<Notice>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut furnaces: Query<&mut Furnace>,
    mut gain: MessageWriter<Gain>,
    (seen, rules): (Res<crate::books::Discovered>, Res<crate::rules::Rules>),
) {
    let free = rules.creative();
    for CraftRequest(i) in reqs.read() {
        let Some(r) = RECIPES.get(*i) else {
            continue;
        };
        if !free && !seen.recipe(r) {
            notice.0 = Some("Этот рецепт ещё закрыт".into());
            continue;
        }
        if !near.has(r.at) {
            notice.0 = Some(format!("Нужна {}рядом", match r.at {
                Station::Workbench => "верстак ",
                _ => "печь ",
            }));
            continue;
        }
        let out = output(&inv, r);
        // Креатив: без материалов и без ожидания у печи.
        let mut oven = if r.at == Station::Furnace && !free { near.furnace.and_then(|e| furnaces.get_mut(e).ok()) } else { None };
        let mut heat = oven.as_ref().map_or(0, |f| f.heat);
        if !free && !take(&mut inv, r, &mut heat) {
            notice.0 = Some("Не хватает материалов".into());
            continue;
        }
        if let Some(f) = oven.as_mut() {
            f.heat = heat;
            f.jobs.push_back((out, r.count));
            continue;
        }
        let at = camera
            .single()
            .map(|c| c.translation() + c.forward().as_vec3() * 0.8)
            .unwrap_or(Vec3::ZERO);
        // Правки 2026-12-12c, этап E: стук молотком по дереву.
        crate::sound::play_here(crate::sound::SfxId::Craft);
        gain.write(Gain {
            item: out,
            count: r.count,
            at,
            wear: 0,
            mods: (r.tier > 0).then(|| r.stack().mods),
        });
    }
}

/// Какие инструменты из `STONE_UNLOCK` у игрока уже были: сделанные своими руками или полученные
/// (кирка и топор даются в начале игры), сохраняется строками `crafted`. Раньше считались только
/// сделанные, и стартовые кирка с топором навсегда закрывали каменные инструменты.
#[derive(Resource, Default)]
pub struct CraftLog(pub std::collections::HashSet<Item>);

/// Открыты ли каменные инструменты (копия `CraftLog::stone_open` для `books::Discovered::recipe`).
pub static STONE_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn sync_log(log: Res<CraftLog>) {
    if log.is_changed() {
        STONE_OPEN.store(log.stone_open(), std::sync::atomic::Ordering::Relaxed);
    }
}

/// Инструмент из `STONE_UNLOCK` появился в инвентаре — отметить его; все четыре — открыть каменные.
/// Пока мир загружается или ещё не выдан стартовый набор, инвентарь чужой (прошлого мира или
/// `Inventory::starter` со всеми инструментами) — не считать.
fn note_tools(
    inv: Res<Inventory>,
    pending: Res<crate::save::PendingLoad>,
    start: Option<Res<crate::save::NewWorldStart>>,
    mut log: ResMut<CraftLog>,
    mut notice: ResMut<Notice>,
) {
    if pending.0.is_some() || start.is_some() {
        return;
    }
    if !inv.is_changed() && !pending.is_changed() {
        return;
    }
    let new: Vec<Item> = inv.slots.iter().chain([&inv.off]).flatten().map(|s| s.item).filter(|i| STONE_UNLOCK.contains(i) && !log.0.contains(i)).collect();
    if new.is_empty() {
        return;
    }
    let was = log.stone_open();
    log.0.extend(new);
    if !was && log.stone_open() {
        notice.0 = Some("Открыты каменные инструменты!".into());
    }
}

impl CraftLog {
    /// Были все деревянные из `STONE_UNLOCK`: открыты каменные.
    pub fn stone_open(&self) -> bool {
        STONE_UNLOCK.iter().all(|i| self.0.contains(i))
    }
}

pub fn log_lines(world: &World) -> Vec<String> {
    let mut v: Vec<&str> = world.resource::<CraftLog>().0.iter().map(|i| i.id()).collect();
    v.sort_unstable();
    v.into_iter().map(|id| format!("crafted {id}")).collect()
}

pub fn load_log(world: &mut World, lines: &[String]) {
    world.resource_mut::<CraftLog>().0 = lines.iter().filter_map(|l| l.trim().strip_prefix("crafted ")).filter_map(|id| Item::from_id(id.trim())).collect();
}

/// Печи: плавка по очереди, огонь, свет и искры.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn furnaces(
    mut commands: Commands,
    time: Res<Time>,
    cycle: Res<crate::sky::DayCycle>,
    assets: Res<PlacedAssets>,
    mut ovens: Query<(&mut Furnace, &Transform, &Children)>,
    mut fire: Query<(&mut Mesh3d, &mut Visibility), With<FireMesh>>,
    mut light: Query<&mut PointLight, With<FireLight>>,
    mut gain: MessageWriter<Gain>,
) {
    let dt = time.delta_secs();
    let now = time.elapsed_secs();
    for (mut f, tf, kids) in &mut ovens {
        if f.jobs.is_empty() && f.remote_lit {
            f.glow = 4.0;
        } else if f.jobs.is_empty() {
            f.glow = (f.glow - dt).max(0.0);
        } else {
            // Плавка идёт по игровому времени: после прыжка готово сразу несколько партий.
            f.glow = 4.0;
            f.t += cycle.dt;
            while f.t >= SMELT_SECS
                && let Some((item, n)) = f.jobs.pop_front()
            {
                f.t -= SMELT_SECS;
                gain.write(Gain {
                    item,
                    count: n,
                    at: tf.transform_point(models::mouth_local()),
                    wear: 0,
                    mods: None,
                });
            }
            if f.jobs.is_empty() {
                f.t = 0.0;
            }
        }
        let burning = f.glow > 0.0;
        f.flick += dt;
        if f.flick > 0.07 {
            f.flick = 0.0;
            f.frame = (f.frame + 1) % assets.fire.len() as u32;
        }
        for c in kids.iter() {
            if let Ok((mut mesh, mut vis)) = fire.get_mut(c) {
                vis.set_if_neq(if burning { Visibility::Inherited } else { Visibility::Hidden });
                let want = &assets.fire[f.frame as usize];
                if mesh.0 != *want {
                    mesh.0 = want.clone();
                }
            }
            if let Ok(mut l) = light.get_mut(c) {
                // Мерцание: две синусоиды разной частоты.
                let k = 1.0 + 0.18 * (now * 13.0).sin() + 0.1 * (now * 29.0).sin();
                l.intensity = if burning { 9_000.0 * k * f.glow.min(1.0) } else { 0.0 };
            }
        }
        // Искры из топки, как у референса: оранжевые квадратики вылетают и гаснут.
        if burning {
            f.ember -= dt;
            if f.ember <= 0.0 {
                let h = (now * 1000.0) as u32;
                f.ember = 0.08 + (h % 7) as f32 * 0.02;
                let side = ((h % 13) as f32 / 6.5 - 1.0) * 0.18;
                let out = tf.rotation * Vec3::Z;
                let right = tf.rotation * Vec3::X;
                commands.spawn((
                    Ember {
                        vel: out * (0.6 + (h % 5) as f32 * 0.15) + right * side * 2.0 + Vec3::Y * 0.9,
                        life: 1.1 + (h % 3) as f32 * 0.3,
                    },
                    Mesh3d(assets.ember.clone()),
                    MeshMaterial3d(assets.ember_mat.clone()),
                    Transform::from_translation(tf.transform_point(models::mouth_local()) + right * side),
                    NotShadowCaster,
                ));
            }
        }
    }
}

fn embers(mut commands: Commands, time: Res<Time>, mut q: Query<(Entity, &mut Ember, &mut Transform)>) {
    let dt = time.delta_secs();
    for (e, mut em, mut tf) in &mut q {
        em.life -= dt;
        if em.life <= 0.0 {
            commands.entity(e).despawn();
            continue;
        }
        // Искра тормозит и падает, к концу уменьшается.
        em.vel *= 1.0 - 1.5 * dt;
        em.vel.y -= 1.2 * dt;
        tf.translation += em.vel * dt;
        tf.scale = Vec3::splat(em.life.min(0.6) / 0.6);
    }
}

/// /chest — открыть ближайший сундук (для снимков окна сундука).
fn chest_cmd(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    player: Query<&Transform, With<Player>>,
    stores: Query<(Entity, &Transform, &ChestStore)>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<Inventory>,
    mut chest: ResMut<ChestView>,
    mut wait: Local<u32>,
) {
    // Сундук, поставленный той же пачкой команд, появляется кадром позже: ждём до 30 кадров.
    for crate::chat::ChatCommand(c) in cmds.read() {
        if c.trim() == "chest" {
            *wait = 30;
        }
    }
    if *wait > 0 {
        *wait -= 1;
        let Ok(p) = player.single() else {
            return;
        };
        let near = stores
            .iter()
            .min_by(|a, b| a.1.translation.distance(p.translation).total_cmp(&b.1.translation.distance(p.translation)));
        if let Some((e, _, store)) = near {
            chest.open = Some(e);
            chest.slots = store.0;
            crate::inventory::set_open(&mut ui, &mut inv, true);
            *wait = 0;
        }
    }
}

/// /place workbench|furnace — поставить в 2,2 м перед собой; /craft <id> — сделать рецепт (для снимков).
#[allow(clippy::too_many_arguments)]
fn commands_in(
    mut commands: Commands,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    player: Query<&Transform, With<Player>>,
    assets: Res<PlacedAssets>,
    mut obstacles: ResMut<Obstacles>,
    mut req: MessageWriter<CraftRequest>,
    mut chat: ResMut<crate::chat::ChatState>,
    time: Res<Time>,
) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        match c.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["place", id] if crate::structures::sites::Kind::from_id(id).is_none() => {
                let (Some(item), Ok(p)) = (Item::from_id(id).filter(|i| i.placeable()), player.single()) else {
                    chat.reply("Что ставить? workbench или furnace", time.elapsed_secs());
                    continue;
                };
                let fwd = p.rotation * Vec3::NEG_Z;
                let at = p.translation + fwd * 2.2;
                let at = Vec3::new(at.x, terrain::surface_y(at.x, at.z) - 0.06, at.z);
                let yaw = (-fwd).x.atan2((-fwd).z);
                spawn_placed(&mut commands, &assets, &mut obstacles, SpawnPlaced { item, at, yaw, store: None });
            }
            ["craft", id] => match RECIPES.iter().position(|r| r.out.id() == *id) {
                Some(i) => {
                    req.write(CraftRequest(i));
                }
                None => chat.reply("Нет такого рецепта", time.elapsed_secs()),
            },
            _ => {}
        }
    }
}

/// /stack — три сундука стопкой перед игроком (для снимков).
fn stack_cmd(mut cmds: MessageReader<crate::chat::ChatCommand>, player: Query<&Transform, With<Player>>, mut spawn: MessageWriter<SpawnPlaced>) {
    let Ok(tf) = player.single() else { return };
    if cmds.read().any(|c| c.0.trim() == "stack") {
        for k in 0..3 {
            let at = tf.translation + Vec3::new(0.0, CHEST_STEP * k as f32, -2.8);
            spawn.write(SpawnPlaced { item: Item::Chest, at, yaw: 0.5 + std::f32::consts::PI, store: None });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fishing::species::Species;
    use crate::inventory::Stack;

    fn inv(items: &[(Item, u32)]) -> Inventory {
        let mut inv = Inventory::empty();
        for (i, (item, n)) in items.iter().enumerate() {
            inv.slots[i] = Some(Stack::new(*item, *n));
        }
        inv
    }

    fn recipe(out: Item) -> &'static Recipe {
        RECIPES.iter().find(|r| r.out == out).expect("рецепт есть")
    }

    #[test]
    fn take_uses_exact_amounts_across_stacks() {
        let mut v = inv(&[(Item::Wood, 5), (Item::Rope, 1), (Item::Wood, 10), (Item::Rope, 3)]);
        assert!(take(&mut v, recipe(Item::Workbench), &mut 0));
        assert_eq!(Need::Item(Item::Wood, 0).have(&v), 3);
        assert_eq!(Need::Item(Item::Rope, 0).have(&v), 2);
    }

    #[test]
    fn missing_lists_what_lacks_and_take_changes_nothing() {
        let mut v = inv(&[(Item::Wood, 20), (Item::Rope, 1)]);
        let before = v.slots;
        assert_eq!(missing(&v, recipe(Item::Workbench)), vec![Need::Item(Item::Rope, 2)]);
        assert!(!take(&mut v, recipe(Item::Workbench), &mut 0));
        assert_eq!(v.slots, before);
    }

    #[test]
    fn maple_wood_and_blackstone_stand_in_for_wood_and_stone() {
        // Каменная кирка: 2 древесины, 4 камня, верёвка — всё из Янтарного Леса.
        let stone = RECIPES.iter().find(|r| r.out == Item::Pickaxe && r.tier == 1).expect("каменная кирка");
        let mut v = inv(&[(Item::MapleWood, 3), (Item::Wood, 2), (Item::Blackstone, 5), (Item::Rope, 1)]);
        assert!(missing(&v, stone).is_empty());
        assert!(take(&mut v, stone, &mut 0));
        assert_eq!(Need::Item(Item::Wood, 0).have(&v), 3);
        assert_eq!(Need::Item(Item::Blackstone, 0).have(&v), 1);
        assert_eq!(stone.stack().name(), "Каменная кирка");
        assert_eq!(recipe(Item::Pickaxe).stack().name(), "Деревянная кирка");
        // Наоборот не работает: обычный камень не чернит.
        assert!(!Item::Stone.fits(Item::Blackstone) && !Item::Wood.fits(Item::MapleWood));
        // Кленовая древесина горит в печи.
        assert_eq!(crate::qol::fuel::smelts(&inv(&[(Item::MapleWood, 3)]), 0), 3);
    }

    #[test]
    fn stone_tools_open_after_all_wooden() {
        let mut log = CraftLog::default();
        for i in [Item::Pickaxe, Item::Axe, Item::Sword, Item::Shovel] {
            log.0.insert(i);
        }
        assert!(!log.stone_open(), "без косы ещё закрыто, лопата не считается");
        log.0.insert(Item::Scythe);
        assert!(log.stone_open());
    }

    #[test]
    fn any_fish_takes_one_fish() {
        let mut v = inv(&[(Item::Fish(Species::Tuna), 2), (Item::Wood, 1)]);
        assert_eq!(output(&v, recipe(Item::CookedFish)), Item::Cooked(Species::Tuna));
        assert!(take(&mut v, recipe(Item::CookedFish), &mut 0));
        assert_eq!(Need::AnyFish(0).have(&v), 1);
        assert_eq!(Need::Item(Item::Wood, 0).have(&v), 0);
    }

    #[test]
    fn every_recipe_makes_something_from_something() {
        for r in RECIPES {
            assert!(r.count > 0 && !r.needs.is_empty(), "{:?}", r.out);
        }
    }

    #[test]
    fn blockers_ray_hits_sphere_in_front_only() {
        let b = Blockers(vec![(Vec3::new(0.0, 1.0, -2.0), 0.6)]);
        assert!(b.ray(Vec3::new(0.0, 1.0, 0.0), Vec3::NEG_Z, 3.2).is_some());
        assert!(b.ray(Vec3::new(0.0, 1.0, 0.0), Vec3::Z, 3.2).is_none());
    }
}
