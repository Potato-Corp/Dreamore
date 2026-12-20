//! Виды предметов и их свойства. Новый предмет = новая строка в `Item` и в таблицах ниже.

use crate::building::blocks::Block;
use crate::camp::ore::Mineral;
use crate::fishing::species::Species;
use crate::nature::flowers::Species as Bloom;

/// Артефакты: коллекционные вещи. Новый артефакт достаточно дописать сюда.
pub const ARTIFACTS: [Item; 4] = [Item::Noob, Item::Coin, Item::Picture, Item::Projector];

/// Предмет в инвентаре.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Item {
    Pickaxe,
    Hammer,
    Axe,
    Scythe,
    Sword,
    Shovel,
    EarthStaff,
    FishingRod,
    FishBasket,
    Wood,
    Stone,
    /// Из клёна (Янтарный Лес): годится везде вместо древесины.
    MapleWood,
    /// Чёрный камень Янтарного Леса: годится везде вместо камня.
    Blackstone,
    Fiber,
    Dirt,
    Sand,
    Fish(Species),
    // Крафт (этап 4).
    Rope,
    Workbench,
    Furnace,
    Glass,
    Brick,
    Charcoal,
    CookedFish,
    /// Жареная рыба своего вида.
    Cooked(Species),
    // Стартовый лагерь и шахта.
    Chest,
    Support,
    Ore(Mineral),
    IronIngot,
    GoldIngot,
    Anvil,
    IronHook,
    GoldHook,
    Wheat,
    /// Семена для грядок (`farm`): пшеницы и редиса; картошку и морковь сажают сами.
    WheatSeeds,
    /// Саженцы и компост (`farm::trees`).
    PalmSapling,
    MapleSapling,
    Compost,
    RadishSeeds,
    Radish,
    Bread,
    // Подводный мир.
    Flint,
    Kelp,
    Pearl,
    /// Чешуя Кевина (`dunes::kevin`): иногда падает в точке его удара.
    SilicaScale,
    /// Панцирь улитки (`critters::snail`): материал рукоятей и вставок на наковальне.
    SnailShell,
    /// Цветок с полянки (`nature::flowers`): срезается косой или мечом.
    Flower(Bloom),
    /// Краситель из цветов (верстак): перекрашивает пуфики и тумбы на слесарном столе.
    Dye(Bloom),
    /// Камыш с берега прудов и речек Янтарного Леса (`world::brooks`): срезается косой.
    Reed,
    /// Трава Янтарного Леса: косится там вместо обычной.
    AmberGrass,
    /// Краситель из камыша (остальные — из цветов, `Dye`).
    BrownDye,
    /// Старая монетка из сундуков построек. Её можно бросить в колодец.
    Coin,
    /// Нуб из ящика на крыше главного корпуса Velora: игрушка, его можно бросать.
    Noob,
    /// Картина в рамке из главного корпуса Velora (артефакт).
    Picture,
    /// Капсула с голограммой (`structures::holo`): ставится, при установке в неё пишут текст. Что внутри — `Mods::parts`.
    Projector,
    /// Секретные жемчужины древнего народа (`structures::pearls`): из ротонды руин и из архива крепости.
    SeaHeart,
    SeaEye,
    /// Мёд из улья (`critters::bees`): бутылочкой, ПКМ.
    HoneyBottle,
    /// Шест отладки: ломает меторий в выживании. Только в каталоге, вкладка оператора.
    DebugStick,
    // Еда и питьё (этап 11).
    Carrot,
    Potato,
    BakedPotato,
    Berries,
    BerryPie,
    /// Яблоко: только из сундуков построек (вагонетка в шахте).
    Apple,
    /// Падает с клёна (Янтарный Лес), в печи — жареные жёлуди.
    Acorn,
    RoastedAcorn,
    Bottle,
    WaterBottle,
    /// Вёдра (`bucket`): пустое, с водой, с хомячком (раскраска — `Mods::parts[0]`), с серным облаком.
    Bucket,
    WaterBucket,
    HamsterBucket,
    SulfurBucket,
    Lamp,
    /// Факел (`qol::torch`).
    Torch,
    Campfire,
    /// Вещи построек мира (`structures::props`): ставятся ЛКМ, ломаются целиком.
    Barrel,
    Tent,
    Minecart,
    /// Вагонетка с сундуком (одна вещь, хранилище внутри).
    ChestCart,
    /// Кровать: сон ночью и точка возрождения.
    Bed,
    /// Строительный блок (`building::blocks`).
    Block(Block),
    /// Облучатель (`irradiator`): постройка, реакции A + B → элемент таблицы Ларбадора.
    Irradiator,
    /// Элемент таблицы Ларбадора (номер клетки, `larbador`).
    Element(u8),
    /// Шлак: неудачная реакция Облучателя.
    Slag,
    /// Торговый автомат (`shop`): продажа руд и бусты за доллары.
    TradingMachine,
    /// Проигрыватель (`records`): играет пластинки вместо музыки биома.
    RecordPlayer,
    /// Пластинка (номер в `records::RECORDS`), находят в сундуках построек.
    Record(u8),
}

/// Сколько предметов одного вида в клетке.
pub const MAX_STACK: u32 = 128;

/// Чем предмет является в руке: от этого зависят модель и взмах.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Tool {
    Pickaxe,
    Hammer,
    Axe,
    Scythe,
    Sword,
    Shovel,
    /// Посох земли: терраформинг на зажатой ЛКМ.
    Staff,
    Rod,
    Basket,
}

/// Как инструмент бьёт: урон по существам и взмахов в секунду.
#[derive(Clone, Copy, Debug)]
pub struct ToolStats {
    /// Пока не используется: понадобится, когда появятся существа.
    #[allow(dead_code)]
    pub damage: f32,
    pub swings_per_sec: f32,
}

impl Item {
    /// Подходит ли предмет туда, где рецепт просит `need`: кленовая древесина — за древесину, чернит — за камень.
    pub fn fits(self, need: Item) -> bool {
        self == need || matches!((need, self), (Item::Wood, Item::MapleWood) | (Item::Stone, Item::Blackstone))
    }

    /// Полено для костра и печи.
    pub fn is_wood(self) -> bool {
        matches!(self, Item::Wood | Item::MapleWood)
    }

    /// Все предметы, включая каждую рыбу.
    pub fn all() -> Vec<Item> {
        let mut v = vec![
            Item::Pickaxe,
            Item::Hammer,
            Item::Axe,
            Item::Scythe,
            Item::Sword,
            Item::Shovel,
            Item::EarthStaff,
            Item::FishingRod,
            Item::FishBasket,
            Item::Wood,
            Item::Stone,
            Item::MapleWood,
            Item::Blackstone,
            Item::Fiber,
            Item::AmberGrass,
            Item::Reed,
            Item::Dirt,
            Item::Sand,
            Item::Rope,
            Item::Workbench,
            Item::Furnace,
            Item::Glass,
            Item::Brick,
            Item::Charcoal,
            Item::CookedFish,
            Item::Chest,
            Item::Support,
            Item::IronIngot,
            Item::GoldIngot,
            Item::Anvil,
            Item::IronHook,
            Item::GoldHook,
            Item::Wheat,
            Item::PalmSapling,
            Item::MapleSapling,
            Item::Compost,
            Item::WheatSeeds,
            Item::RadishSeeds,
            Item::Bread,
            Item::Flint,
            Item::Kelp,
            Item::Pearl,
            Item::SilicaScale,
            Item::SnailShell,
            Item::Coin,
            Item::Noob,
            Item::Picture,
            Item::Projector,
            Item::SeaHeart,
            Item::SeaEye,
            Item::Carrot,
            Item::Radish,
            Item::Potato,
            Item::BakedPotato,
            Item::Berries,
            Item::Apple,
            Item::BerryPie,
            Item::Acorn,
            Item::RoastedAcorn,
            Item::Bottle,
            Item::WaterBottle,
            Item::HoneyBottle,
            Item::DebugStick,
            Item::Bucket,
            Item::WaterBucket,
            Item::HamsterBucket,
            Item::SulfurBucket,
            Item::Lamp,
            Item::Torch,
            Item::Campfire,
            Item::Barrel,
            Item::Tent,
            Item::Minecart,
            Item::ChestCart,
            Item::Bed,
        ];
        v.extend(Block::ALL.into_iter().map(Item::Block));
        v.extend(Species::ALL.into_iter().map(Item::Cooked));
        v.extend(Species::ALL.into_iter().map(Item::Fish));
        v.extend(Mineral::ALL.into_iter().map(Item::Ore));
        v.extend([Item::Irradiator, Item::Slag, Item::TradingMachine, Item::RecordPlayer]);
        v.extend((0..crate::records::RECORDS.len() as u8).map(Item::Record));
        v.extend(crate::larbador::table().elements.iter().map(|e| Item::Element(e.n)));
        v.extend(Bloom::ALL.into_iter().map(Item::Flower));
        v.extend(Bloom::ALL.into_iter().map(Item::Dye));
        v.push(Item::BrownDye);
        v
    }

    pub fn name(self) -> &'static str {
        match self {
            Item::Pickaxe => "Кирка",
            Item::Hammer => "Молот",
            Item::Axe => "Топор",
            Item::Scythe => "Коса",
            Item::Shovel => "Лопата",
            Item::EarthStaff => "Посох земли",
            Item::Sword => "Меч",
            Item::FishingRod => "Удочка",
            Item::FishBasket => "Корзина для рыбы",
            Item::Wood => "Древесина",
            Item::Stone => "Камень",
            Item::MapleWood => "Кленовая древесина",
            Item::Blackstone => "Чернит",
            Item::Fiber => "Трава",
            Item::Reed => "Камыш",
            Item::AmberGrass => "Оранжевая трава",
            Item::BrownDye => "Коричневый краситель",
            Item::Dirt => "Земля",
            Item::Sand => "Песок",
            Item::Fish(s) => s.info().name,
            Item::Flower(s) => s.name(),
            Item::Dye(s) => s.dye_name(),
            Item::Rope => "Верёвка",
            Item::Workbench => "Верстак",
            Item::Furnace => "Печь",
            Item::Glass => "Стекло",
            Item::Brick => "Каменный кирпич",
            Item::Charcoal => "Уголь",
            Item::CookedFish => "Жареная рыба",
            Item::Chest => "Сундук",
            Item::Support => "Деревянная крепь",
            Item::Ore(m) => m.name(),
            Item::IronIngot => "Железный слиток",
            Item::GoldIngot => "Золотой слиток",
            Item::Anvil => "Наковальня",
            Item::IronHook => "Железный крюк",
            Item::GoldHook => "Золотой крюк",
            Item::Wheat => "Пшеница",
            Item::PalmSapling => "Саженец пальмы",
            Item::MapleSapling => "Саженец клёна",
            Item::Compost => "Компост",
            Item::WheatSeeds => "Семена пшеницы",
            Item::RadishSeeds => "Семена редиса",
            Item::Radish => "Редис",
            Item::Bread => "Хлеб",
            Item::Flint => "Кремень",
            Item::Kelp => "Ламинария",
            Item::Pearl => "Жемчужина",
            Item::Coin => "Монетка",
            Item::Noob => "Нуб",
            Item::Picture => "Картина в рамке",
            Item::Projector => "Капсула с голограммой",
            Item::SeaHeart => "Сердце моря",
            Item::SeaEye => "Глаз Морей",
            Item::SilicaScale => "Кремнистая чешуя",
            Item::SnailShell => "Панцирь улитки",
            Item::Cooked(s) => s.cooked_name(),
            Item::Carrot => "Морковь",
            Item::Potato => "Картошка",
            Item::BakedPotato => "Печёная картошка",
            Item::Berries => "Ягоды",
            Item::Apple => "Яблоко",
            Item::BerryPie => "Ягодный пирог",
            Item::Acorn => "Жёлудь",
            Item::RoastedAcorn => "Жареные жёлуди",
            Item::Bottle => "Бутылочка",
            Item::WaterBottle => "Бутылочка с водой",
            Item::HoneyBottle => "Бутылочка мёда",
            Item::DebugStick => "Шест отладки",
            Item::Bucket => "Ведро",
            Item::WaterBucket => "Ведро с водой",
            Item::HamsterBucket => "Ведро с хомячком",
            Item::SulfurBucket => "Ведро с серным облаком",
            Item::Lamp => "Фонарь",
            Item::Torch => "Факел",
            Item::Campfire => "Костёр",
            Item::Barrel => "Бочка",
            Item::Tent => "Палатка",
            Item::Minecart => "Вагонетка",
            Item::ChestCart => "Вагонетка с сундуком",
            Item::Bed => "Кровать",
            Item::Irradiator => "Облучатель",
            Item::Slag => "Шлак",
            Item::TradingMachine => "Торговый автомат",
            Item::RecordPlayer => "Проигрыватель",
            Item::Record(n) => crate::records::record(n).map_or("Пластинка", |r| r.name),
            Item::Element(n) => crate::larbador::element(n).map_or("Элемент", |e| e.name.as_str()),
            Item::Block(b) => b.name(),
        }
    }

    /// Короткое имя для команды /give.
    pub fn id(self) -> &'static str {
        match self {
            Item::Pickaxe => "pickaxe",
            Item::Hammer => "hammer",
            Item::Axe => "axe",
            Item::Scythe => "scythe",
            Item::Sword => "sword",
            Item::Shovel => "shovel",
            Item::EarthStaff => "earthstaff",
            Item::FishingRod => "rod",
            Item::FishBasket => "basket",
            Item::Wood => "wood",
            Item::Stone => "stone",
            Item::MapleWood => "maplewood",
            Item::Blackstone => "blackstone",
            Item::Fiber => "fiber",
            Item::Reed => "reed",
            Item::AmberGrass => "amber_grass",
            Item::BrownDye => "dye_brown",
            Item::Dirt => "dirt",
            Item::Sand => "sand",
            Item::Fish(s) => s.info().id,
            Item::Flower(s) => s.id(),
            Item::Dye(s) => s.dye_id(),
            Item::Rope => "rope",
            Item::Workbench => "workbench",
            Item::Furnace => "furnace",
            Item::Glass => "glass",
            Item::Brick => "brick",
            Item::Charcoal => "charcoal",
            Item::CookedFish => "cookedfish",
            Item::Chest => "chest",
            Item::Support => "support",
            Item::Ore(m) => m.id(),
            Item::IronIngot => "ironingot",
            Item::GoldIngot => "goldingot",
            Item::Anvil => "anvil",
            Item::IronHook => "ironhook",
            Item::GoldHook => "goldhook",
            Item::Wheat => "wheat",
            Item::PalmSapling => "palm_sapling",
            Item::MapleSapling => "maple_sapling",
            Item::Compost => "compost",
            Item::WheatSeeds => "wheat_seeds",
            Item::RadishSeeds => "radish_seeds",
            Item::Radish => "radish",
            Item::Bread => "bread",
            Item::Flint => "flint",
            Item::Kelp => "kelp",
            Item::Pearl => "pearl",
            Item::Coin => "coin",
            Item::Noob => "noob",
            Item::Picture => "picture",
            Item::Projector => "projector",
            Item::SeaHeart => "sea_heart",
            Item::SeaEye => "sea_eye",
            Item::SilicaScale => "silica_scale",
            Item::SnailShell => "snail_shell",
            Item::Cooked(s) => s.cooked_id(),
            Item::Carrot => "carrot",
            Item::Potato => "potato",
            Item::BakedPotato => "bakedpotato",
            Item::Berries => "berries",
            Item::Apple => "apple",
            Item::BerryPie => "berrypie",
            Item::Acorn => "acorn",
            Item::RoastedAcorn => "roastedacorn",
            Item::Bottle => "bottle",
            Item::WaterBottle => "waterbottle",
            Item::HoneyBottle => "honeybottle",
            Item::DebugStick => "debugstick",
            Item::Bucket => "bucket",
            Item::WaterBucket => "water_bucket",
            Item::HamsterBucket => "hamster_bucket",
            Item::SulfurBucket => "sulfur_bucket",
            Item::Lamp => "lamp",
            Item::Torch => "torch",
            Item::Campfire => "campfire",
            Item::Barrel => "barrel",
            Item::Tent => "tent",
            Item::Minecart => "minecart",
            Item::ChestCart => "chestcart",
            Item::Bed => "bed",
            Item::Irradiator => "irradiator",
            Item::Slag => "slag",
            Item::TradingMachine => "trading_machine",
            Item::RecordPlayer => "record_player",
            Item::Record(n) => crate::records::record(n).map_or("record", |r| r.item_id),
            Item::Element(n) => crate::larbador::item_id(n),
            Item::Block(b) => b.id(),
        }
    }

    pub fn from_id(id: &str) -> Option<Item> {
        Item::all().into_iter().find(|i| i.id() == id)
    }

    pub fn tool(self) -> Option<Tool> {
        Some(match self {
            Item::Pickaxe => Tool::Pickaxe,
            Item::Hammer => Tool::Hammer,
            Item::Axe => Tool::Axe,
            Item::Scythe => Tool::Scythe,
            Item::Sword => Tool::Sword,
            Item::Shovel => Tool::Shovel,
            Item::EarthStaff => Tool::Staff,
            Item::FishingRod => Tool::Rod,
            Item::FishBasket => Tool::Basket,
            _ => return None,
        })
    }

    /// Артефакт: коллекционная вещь (вкладка «Артефакты» в каталоге). Новые — в `ARTIFACTS`.
    pub fn artifact(self) -> bool {
        ARTIFACTS.contains(&self)
    }

    /// Секретный предмет: в мире есть только на своём месте, в каталоге — среди артефактов.
    pub fn secret(self) -> bool {
        matches!(self, Item::SeaHeart | Item::SeaEye)
    }

    /// Сколько штук влезает в одну клетку.
    pub fn max_stack(self) -> u32 {
        // Пластинки не стакаются (правки 2026-12-12c, этап E).
        if self.tool().is_some() || matches!(self, Item::Record(_) | Item::SeaHeart | Item::SeaEye | Item::WaterBucket | Item::HamsterBucket | Item::SulfurBucket) {
            1
        } else if self.station() && self != Item::Torch {
            8
        } else if matches!(self, Item::Pearl | Item::SilicaScale | Item::Element(_) | Item::Minecart | Item::ChestCart | Item::Noob | Item::Picture | Item::Projector | Item::Bucket) {
            16
        } else {
            MAX_STACK
        }
    }

    /// Держат двумя руками: вторая рука занята.
    pub fn two_handed(self) -> bool {
        matches!(self, Item::Scythe | Item::EarthStaff | Item::FishingRod)
    }

    /// Ставится в мир (ПКМ): верстак, печь.
    /// Ставится в мир как постройка (`craft::Placed`): станции и картина.
    pub fn placeable(self) -> bool {
        self.station() || matches!(self, Item::Picture | Item::Projector)
    }

    pub fn station(self) -> bool {
        matches!(self, Item::Workbench | Item::Furnace | Item::Chest | Item::Support | Item::Anvil | Item::Lamp | Item::Torch | Item::Campfire | Item::Irradiator | Item::TradingMachine | Item::RecordPlayer)
    }

    /// Инструмент, который улучшает наковальня (лезвие и рукоять).
    pub fn upgradable(self) -> bool {
        matches!(self, Item::Pickaxe | Item::Hammer | Item::Axe | Item::Scythe | Item::Sword | Item::Shovel)
    }

    /// Слово для имени по материалу и женский ли род.
    pub fn noun(self) -> Option<(&'static str, bool)> {
        Some(match self {
            Item::Pickaxe => ("кирка", true),
            Item::Hammer => ("молот", false),
            Item::Axe => ("топор", false),
            Item::Scythe => ("коса", true),
            Item::Sword => ("меч", false),
            Item::Shovel => ("лопата", true),
            Item::FishingRod => ("удочка", true),
            _ => return None,
        })
    }

    /// Сколько использований выдерживает инструмент (`None` — вечный).
    pub fn max_wear(self) -> Option<u16> {
        Some(match self {
            Item::Pickaxe | Item::Axe | Item::Shovel => 260,
            Item::Hammer => 320,
            Item::EarthStaff => 400,
            Item::Scythe | Item::Sword => 220,
            Item::FishingRod => 150,
            _ => return None,
        })
    }

    /// Съедобное: сколько голода и какая анимация (viewmodel/eating.rs).
    pub fn food(self) -> Option<crate::viewmodel::eating::Food> {
        use crate::viewmodel::eating::{Food, FoodAnimKind as K};
        let food = |hunger, anim| Some(Food { hunger, anim, secs: None });
        match self {
            Item::Bread => food(25.0, K::Bread),
            Item::CookedFish => food(35.0, K::Fish),
            Item::Kelp => food(8.0, K::Kelp),
            Item::Cooked(s) => food(s.cooked_hunger(), K::Fish),
            Item::Carrot => food(12.0, K::Generic),
            Item::Radish => food(9.0, K::Generic),
            Item::Potato => food(6.0, K::Generic),
            Item::BakedPotato => food(28.0, K::Bread),
            Item::Berries => food(7.0, K::Pop),
            Item::Apple => food(14.0, K::Generic),
            Item::BerryPie => food(50.0, K::Bread),
            Item::Acorn => food(3.0, K::Pop),
            Item::RoastedAcorn => food(30.0, K::Pop),
            Item::WaterBottle => food(0.0, K::Drink),
            Item::HoneyBottle => food(24.0, K::Drink),
            _ => None,
        }
    }

    /// Сколько жажды утоляет (хардкор).
    pub fn drink(self) -> f32 {
        match self {
            Item::WaterBottle => 45.0,
            Item::HoneyBottle => 10.0,
            // Сочная еда чуть утоляет жажду (просьба пользователя 2026-12-04).
            Item::Berries => 8.0,
            Item::BerryPie => 6.0,
            Item::Apple => 7.0,
            Item::Carrot => 4.0,
            Item::Radish => 5.0,
            Item::Kelp => 4.0,
            Item::BakedPotato => 2.0,
            Item::Fish(_) | Item::Cooked(_) | Item::CookedFish => 2.0,
            _ => 0.0,
        }
    }

    /// Вес одной штуки, кг (сила всплеска).
    pub fn mass(self) -> f32 {
        match self {
            Item::Fish(s) | Item::Cooked(s) => {
                let (a, b) = s.info().mass;
                a + (b - a) * 0.3
            }
            Item::Fiber | Item::AmberGrass | Item::Reed | Item::Wheat | Item::Kelp | Item::Berries | Item::Pearl | Item::Rope | Item::Acorn | Item::RoastedAcorn | Item::SnailShell => 0.1,
            Item::Flower(_) | Item::WheatSeeds | Item::RadishSeeds => 0.03,
            Item::PalmSapling | Item::MapleSapling => 0.3,
            Item::Compost => 0.2,
            Item::Dye(_) | Item::BrownDye => 0.2,
            Item::Carrot | Item::Radish | Item::Apple | Item::Potato | Item::BakedPotato | Item::Bread | Item::BerryPie | Item::CookedFish | Item::Bottle | Item::Charcoal | Item::Flint => 0.3,
            Item::WaterBottle | Item::Glass | Item::Sand | Item::Dirt | Item::Wood | Item::MapleWood | Item::IronHook | Item::GoldHook => 0.8,
            Item::Ore(_) | Item::Stone | Item::Blackstone | Item::Brick | Item::Block(_) => 2.0,
            Item::IronIngot => 4.0,
            Item::Bucket | Item::SulfurBucket => 2.0,
            Item::HamsterBucket => 2.3,
            Item::WaterBucket => 10.0,
            Item::GoldIngot => 8.0,
            Item::Anvil => 120.0,
            Item::Irradiator => 150.0,
            Item::TradingMachine => 140.0,
            Item::RecordPlayer => 25.0,
            Item::Record(_) => 0.2,
            Item::Element(_) => 0.5,
            Item::Slag => 1.5,
            Item::Furnace => 90.0,
            Item::Workbench | Item::Chest => 40.0,
            Item::Support | Item::Campfire => 12.0,
            Item::Barrel => 20.0,
            Item::Tent => 6.0,
            Item::Minecart => 60.0,
            Item::ChestCart => 90.0,
            Item::Bed => 30.0,
            Item::Hammer => 9.0,
            Item::Noob => 1.5,
            _ => 3.0,
        }
    }

    /// Порядок групп при сортировке: инструменты, ресурсы, рыба.
    pub fn sort_group(self) -> u8 {
        match self {
            _ if self.tool().is_some() => 0,
            _ if self.station() => 0,
            Item::Fish(_) => 2,
            _ if self.food().is_some() => 2,
            _ => 1,
        }
    }

    /// Тип предмета для карточки и цвет его надписи.
    pub fn kind(self) -> (&'static str, [f32; 3]) {
        match self {
            Item::Fish(s) if s.animal() => ("Морское животное", s.info().rarity.color()),
            Item::Fish(s) => ("Рыба", s.info().rarity.color()),
            _ if self.tool().is_some() => ("Инструмент", [1.0, 0.82, 0.35]),
            _ if self.station() => ("Постройка", [0.45, 0.92, 1.0]),
            Item::Block(b) if b.station() => ("Постройка", [0.45, 0.92, 1.0]),
            Item::Barrel | Item::Tent | Item::Minecart | Item::ChestCart | Item::Bed => ("Постройка", [0.45, 0.92, 1.0]),
            Item::Block(Block::Meteor) => ("Оператор", [0.72, 0.60, 1.0]),
            Item::Block(_) => ("Блок", [0.45, 0.92, 1.0]),
            _ if self.secret() => ("Секретный предмет", [0.62, 0.92, 1.0]),
            _ if self.artifact() => ("Артефакт", [1.0, 0.86, 0.30]),
            Item::WaterBottle => ("Питьё", [0.45, 0.80, 1.0]),
            Item::DebugStick => ("Оператор", [0.72, 0.60, 1.0]),
            _ if self.food().is_some() => ("Еда", [1.0, 0.62, 0.40]),
            Item::Ore(m) => ("Минерал", m.glow()),
            Item::Element(n) => ("Элемент таблицы", crate::larbador::color(n)),
            Item::SilicaScale => ("Трофей", [1.0, 0.35, 0.21]),
            Item::Record(_) => ("Пластинка", [0.95, 0.55, 0.85]),
            Item::Dye(_) | Item::BrownDye => ("Краситель", [1.0, 0.70, 0.85]),
            Item::Flower(_) => ("Цветок", [1.0, 0.80, 0.90]),
            Item::Bucket | Item::WaterBucket | Item::HamsterBucket | Item::SulfurBucket | Item::Bottle | Item::Rope | Item::Glass | Item::Brick | Item::Charcoal | Item::IronIngot | Item::GoldIngot | Item::IronHook | Item::GoldHook | Item::SnailShell => ("Материал", [0.80, 0.80, 1.0]),
            _ => ("Ресурс", [0.62, 0.95, 0.55]),
        }
    }

    /// Редкость 1..=5 (ромбики на карточке) и её цвет.
    pub fn rarity(self) -> (u8, [f32; 3]) {
        use crate::fishing::species::Rarity;
        let level = match self {
            Item::Fish(s) => match s.info().rarity {
                Rarity::Common => 1,
                Rarity::Uncommon => 2,
                Rarity::Rare => 3,
                Rarity::Epic => 4,
                Rarity::Legendary => 5,
            },
            Item::Ore(m) => m.rarity(),
            Item::Element(n) => crate::larbador::rarity(n),
            Item::Irradiator | Item::SeaHeart | Item::SeaEye => 5,
            Item::TradingMachine => 4,
            Item::RecordPlayer | Item::Record(_) => 3,
            Item::WheatSeeds | Item::RadishSeeds | Item::Radish | Item::PalmSapling | Item::MapleSapling | Item::Compost => 1,
            Item::Wood | Item::Stone | Item::Fiber | Item::AmberGrass | Item::Reed | Item::Dirt | Item::Sand | Item::MapleWood | Item::Blackstone => 1,
            Item::Workbench | Item::Furnace | Item::Glass | Item::Charcoal | Item::IronIngot | Item::IronHook | Item::SilicaScale | Item::SnailShell => 3,
            Item::GoldIngot | Item::GoldHook | Item::Anvil | Item::Pearl => 4,
            _ => 2,
        };
        let color = match level {
            1 => [0.86, 0.90, 0.96],
            2 => [0.45, 0.95, 0.50],
            3 => [0.40, 0.68, 1.00],
            4 => [0.78, 0.50, 1.00],
            _ => [1.00, 0.80, 0.28],
        };
        (level, color)
    }

    /// Описание в карточке предмета.
    #[allow(dead_code)]
    pub fn description(self) -> String {
        match self {
            Item::Pickaxe => "Разбивает камни (крестик на камне — двойной урон) и копает землю. G меняет форму ямы.".into(),
            Item::Hammer => "Тяжёлый молот проходчика. В шахте пробивает ход 3×3 вперёд и сам ставит крепь из инвентаря каждые 3 м. Камни бьёт как кирка.".into(),
            Item::Axe => "Рубит пальмы. Бей в красный крестик на стволе — дерево падает быстрее и даёт больше древесины.".into(),
            Item::Scythe => "Косит траву широким махом, собирает траву для верёвок и крафта. ПКМ по траве — вспахать грядку: посевам нужны вода и свет, ночью — лампа, факел или костёр рядом. Созревшие посевы срезает сразу.".into(),
            Item::Shovel => "Копает землю и песок, как кирка, но только на поверхности.".into(),
            Item::EarthStaff => "Терраформинг: зажми ЛКМ — рельеф меняется под жёлтыми кольцами. Y — режим (поднять, опустить, выровнять, сгладить).".into(),
            Item::Sword => "Оружие. Траву тоже срезает, но коса справляется лучше.".into(),
            Item::FishingRod => "ЛКМ — заброс. Дождись «!», подсеки и останови стрелку в зелёной зоне.".into(),
            Item::FishBasket => "Поставь у воды (ПКМ): улов рядом сам попадает внутрь. E с рыбой в руке — положить.".into(),
            Item::Wood => "Древесина с пальм. Пойдёт на постройки и инструменты.".into(),
            Item::Stone => "Обломки камня. Пойдут на инструменты и стены.".into(),
            Item::MapleWood => "Древесина клёна из Янтарного Леса. Годится везде вместо обычной, на слесарном столе — кленовые бревно и доски.".into(),
            Item::Blackstone => "Чёрный камень Янтарного Леса. Годится вместо камня, на слесарном столе — чернитовые блоки и кирпич.".into(),
            Item::Fiber => "Пучок травы: из него плетут верёвки.".into(),
            Item::Reed => "Стебли рогоза с берега прудов и речек Янтарного Леса. Срезается косой. Три — верёвка, два — коричневый краситель.".into(),
            Item::AmberGrass => "Трава Янтарного Леса. Из трёх пучков плетут верёвку.".into(),
            Item::BrownDye => "Краситель из камыша. На слесарном столе вместе с пуфиком или тумбой перекрашивает их в коричневый.".into(),
            Item::Dirt => "Земля из ям. Пригодится для терраформинга.".into(),
            Item::Sand => "Песок с пляжа и дна. Из него выйдет стекло.".into(),
            Item::Rope => "Сплетена из травы. Нужна для верстака, удочек и корзин.".into(),
            Item::Workbench => "Поставь (ПКМ) и встань рядом: в окне крафта появятся рецепты посложнее. Забрать — ударить топором.".into(),
            Item::Furnace => "Поставь (ПКМ) и встань рядом: плавит песок в стекло, камень в кирпич, жарит рыбу. Топливо — уголь или древесина. Забрать — ударить киркой.".into(),
            Item::Glass => "Переплавленный песок. Для окон и ламп.".into(),
            Item::Brick => "Обожжённый камень. Для крепких стен.".into(),
            Item::Charcoal => "Пережжённая древесина. Хорошее топливо.".into(),
            Item::CookedFish => "Горячая и сытная. ПКМ — съесть: хорошо утоляет голод.".into(),
            Item::Chest => "Поставь (ПКМ) и открой на E: 18 клеток для вещей. Забрать — ударить топором (вещи выпадут).".into(),
            Item::Support => "Ставится в шахте (ПКМ). Держит потолок на 2 клетки вокруг: без неё новый проход обвалится.".into(),
            Item::Ore(m) => match m.price_range() {
                Some((lo, hi)) => format!("{} Цена {lo}–{hi} $, чем крупнее кристалл, тем дороже.", m.description()),
                None => m.description().into(),
            },
            Item::IronIngot => "Выплавлен в печи из железной руды. Для инструментов и механизмов.".into(),
            Item::GoldIngot => "Выплавлен в печи из золотой руды. Мягкий и очень ценный.".into(),
            Item::Anvil => "Поставь (ПКМ) и открой на E: имя, улучшение удочек и инструментов. Забрать — ударить киркой.".into(),
            Item::IronHook | Item::GoldHook => "Ставится на удочку на наковальне: чаще клюёт, шире зелёная зона.".into(),
            Item::Wheat => "Колосья с грядки или из стога сена. Из пшеницы в печи пекут хлеб.".into(),
            Item::PalmSapling => "Падает со срубленной пальмы. ПКМ по земле — посадить почти где угодно. Вырастет сама; пока молодая, её можно выкопать на E с любым предметом в руке.".into(),
            Item::MapleSapling => "Падает со срубленного клёна. ПКМ по земле — посадить почти где угодно. Растёт дольше пальмы; пока молодой, его можно выкопать на E с любым предметом в руке.".into(),
            Item::Compost => "ПКМ по посеву или молодому дереву — оно сразу подрастёт. Делается из травы или остатков еды с землёй.".into(),
            Item::WheatSeeds => "Попадаются в скошенной траве. ПКМ по грядке — посадить. Пшеница растёт и без воды, но медленно, а свет нужен и ей.".into(),
            Item::RadishSeeds => "Попадаются в скошенной траве. ПКМ по грядке — посадить. Редис растёт быстрее всех, но только на влажной земле и при свете.".into(),
            Item::Radish => "Хрустящий и сочный, с грядки. ПКМ — съесть.".into(),
            Item::Bread => "Тёплый хлеб из печи. ПКМ — съесть: утоляет голод.".into(),
            Item::Flint => "Острый осколок со дна. Пригодится для крафта.".into(),
            Item::Kelp => "Морская капуста. ПКМ — съесть: немного утоляет голод.".into(),
            Item::Cooked(s) => format!("{} с печи. ПКМ — съесть: сытность {:.0}.", s.cooked_name(), s.cooked_hunger()),
            Item::Flower(s) => format!("Цветок с полянки, срезан косой или мечом. На верстаке из двух — {}.", s.dye_name().to_lowercase()),
            Item::Dye(_) => "Краситель из цветов. На слесарном столе вместе с пуфиком или тумбой перекрашивает их в свой цвет.".into(),
            Item::Carrot => "Иногда выпадает из травы. ПКМ — съесть, а по грядке — посадить.".into(),
            Item::Potato => "Иногда выпадает из травы. Можно съесть сырой, но лучше испечь в печи. ПКМ по грядке — посадить.".into(),
            Item::BakedPotato => "Горячая картошка из печи. ПКМ — съесть.".into(),
            Item::Apple => "Нашлось в старой вагонетке. ПКМ — съесть.".into(),
            Item::Berries => "С кустов с красными ягодами. ПКМ — съесть, а с пшеницей выйдет пирог.".into(),
            Item::BerryPie => "Пирог с ягодами из печи. ПКМ — съесть: очень сытный.".into(),
            Item::Acorn => "Падает с клёнов Янтарного Леса. Сырой горчит и почти не насыщает: пожарь в печи или на костре.".into(),
            Item::RoastedAcorn => "Горсть жареных жёлудей. ПКМ — съесть: хорошо утоляет голод.".into(),
            Item::Bottle => "Стеклянная бутылочка. ПКМ по воде — набрать, по улью — собрать мёд.".into(),
            Item::HoneyBottle => "Густой мёд из улья. ПКМ — съесть: утоляет голод и немного жажду. Улей наполняется снова через 10 минут.".into(),
            Item::DebugStick => "Админский шест. Только он ломает меторий в выживании, с одного удара.".into(),
            Item::Block(Block::Meteor) => "Порода, которую не берёт ни один инструмент. В выживании её ломает только шест отладки, в креативе — один удар.".into(),
            Item::WaterBottle => "Вода с собой. ПКМ — выпить: утоляет жажду. ПКМ по грядке — полить её и соседние.".into(),
            Item::Bucket => "Железное ведро. ПКМ по воде, хомячку или серному пару в шахте — набрать.".into(),
            Item::WaterBucket => "ПКМ по грядке — полить сразу 5×5, в другое место — вылить.".into(),
            Item::HamsterBucket => "Ему там уютно. ПКМ по земле — выпустить.".into(),
            Item::SulfurBucket => "Ядовитый газ из серной реки. ПКМ — выплеснуть облако: жжёт и мутит всех, кто в нём стоит.".into(),
            Item::Torch => "Светит в руке. ПКМ — поставить на пол или на стену шахты. Забрать — E.".into(),
            Item::Barrel => "Поставь (ПКМ) на землю. Тяжёлый брошенный предмет её сдвигает, удар инструментом — сломать.".into(),
            Item::Tent => "Поставь (ПКМ) на землю. Ночью E — поспать до утра.".into(),
            Item::Minecart => "Ставится только на рельсы (ПКМ). E — сесть, W/S — ехать, пробел — выйти.".into(),
            Item::ChestCart => "Ставится только на рельсы (ПКМ). E — открыть сундук, толкать — идти в неё. Сломать — вещи выпадут.".into(),
            Item::Bed => "Поставь (ПКМ) на землю. E — возрождаться у неё, ночью ещё и поспать до утра.".into(),
            Item::Irradiator => "Поставь (ПКМ). Брось (Q) по предмету в левое отверстие, открой терминал на E и запусти реакцию: A + B → элемент. Готовое вылетит из правого отверстия. Забрать — ударить киркой.".into(),
            Item::TradingMachine => "Поставь (ПКМ) и открой терминал на E: продажа руд за доллары (цены плавают, на один минерал спрос) и бусты на время — скорость, удача, Haste. Забрать — ударить киркой.".into(),
            Item::RecordPlayer => "Поставь (ПКМ). E с пластинкой в руке — поставить и слушать, E — стоп или снова играть, Shift+E — достать пластинку. Пока играет, музыка вокруг молчит. Забрать — топором.".into(),
            Item::Record(_) => "Возьми в руку и нажми E у проигрывателя. Пластинки находят в сундуках построек.".into(),
            Item::Slag => "Остаток неудачной реакции Облучателя. Ни на что не годится.".into(),
            Item::Element(n) => crate::larbador::element(n).map_or(String::new(), |e| format!("{} Клетка {} таблицы Ларбадора.", e.text, e.n)),
            Item::Campfire => "Поставь (ПКМ) на землю. E с древесиной — подкинуть, E без неё — решётка на 4 куска. Забрать — топором или киркой.".into(),
            Item::Lamp => "Ставится на землю (ПКМ), а под крышей беседки и под сводом шахты вешается. Забрать — E.".into(),
            Item::Block(Block::Locksmith) => "Стол на две клетки. ПКМ — поставить, V — повернуть, E — крафт 3×3: блоки, ступени, плиты, столбы.".into(),
            Item::Block(Block::Kiln) => "Печь для стекла на две клетки. ПКМ — поставить, V — повернуть, E — крафт 3×3.".into(),
            Item::Block(Block::Door | Block::MapleDoor) => "Дверь в две клетки, нужна опора снизу. ПКМ — поставить, V — повернуть, E — открыть. Петли с той стороны, куда целишься.".into(),
            Item::Block(Block::Trapdoor | Block::MapleTrapdoor) => "Люк в одну клетку, внизу или вверху. ПКМ — поставить, V — повернуть, E — открыть.".into(),
            Item::Block(Block::Pane) => "Тонкое стекло для окон: само соединяется с соседями. ПКМ — поставить, V — повернуть.".into(),
            Item::Block(Block::Curved) => "Стеклянный угол со скруглением. ПКМ — первая точка, ещё раз ПКМ — вторая (до 4 блоков в каждую сторону). V — другой угол, ЛКМ — отмена.".into(),
            Item::Block(Block::Pedestal) => "Каменная подставка. ПКМ — поставить, V — повернуть. E с предметом в руке — поставить его сверху, ещё раз E — забрать.".into(),
            Item::Block(Block::Frame) => "Рамка на стену для любого предмета. ПКМ по стене — повесить. E с предметом в руке — вставить, ещё раз E — забрать.".into(),
            Item::Block(Block::Bridge | Block::StoneBridge) => "Настил с перилами. Поставь первый у края, потом целься в сам мост: новая часть встаёт впереди, а если целиться в край или перила — сбоку, и мост становится шире. R — повернуть, чтобы сделать ветку.".into(),
            Item::Block(Block::StoneColumn | Block::BlackColumn | Block::MapleColumn) => "Ставь одну на другую: база появится внизу, капитель — вверху. ПКМ — поставить.".into(),
            Item::Block(Block::StoneArch | Block::BrickArch | Block::BlackArch) => "Половина свода. Две арки навстречу друг другу — целый проём. ПКМ — поставить, V — повернуть.".into(),
            Item::Block(Block::NoobStatue) => "Памятник нубу. ПКМ — поставить, V — повернуть.".into(),
            Item::Block(b) => match b.turns() {
                true => "Строительный блок. ПКМ — поставить, V — повернуть.".into(),
                false => "Строительный блок. ПКМ — поставить.".into(),
            },
            Item::Pearl => "Жемчужина из раковины. Очень ценная.".into(),
            Item::Noob => "Мягкий нуб из ящика на крыше Velora. Зажми ЛКМ, чтобы взять в руки, ПКМ — бросить. Кто-то набил ими целый ящик…".into(),
            Item::Picture => "Картина в рамке из главного корпуса Velora. Кто её повесил и зачем — неизвестно.".into(),
            Item::Projector => "Капсула с зелёной линзой. ПКМ — поставить, в пустую можно записать свой текст. E — включить, забрать — киркой.".into(),
            Item::SeaHeart => "Лежало в чаше подводной ротонды и ни разу не погасло. Тёплое, и внутри будто плещется вода.".into(),
            Item::SeaEye => "Лежал на столе в архиве крепости. Куда его ни поверни, он смотрит в сторону моря.".into(),
            Item::Coin => "Старая монетка, кто-то оставил её в заброшенном месте. Говорят, если бросить монетку в колодец…".into(),
            Item::SnailShell => "Пустой панцирь улитки: лёгкий, гладкий и неожиданно прочный. На наковальне идёт на рукояти инструментов и вставки удочки, 2 шт. — лучше железа, хуже золота.".into(),
            Item::SilicaScale => "Обломок панциря Кевина, бледный, как выбеленная кость. Иногда остаётся там, где он ударил. Трофей, цена 180 $.".into(),
            Item::Fish(s) => {
                let i = s.info();
                let when = if s.bottom() {
                    " Живёт на дне, берут руками (E)."
                } else if i.night {
                    " Клюёт только ночью."
                } else {
                    ""
                };
                format!(
                    "Вес {:.1}–{:.1} кг. Назначение: {}. Глубже {:.1} м.{when}",
                    i.mass.0,
                    i.mass.1,
                    i.purpose.name(),
                    i.depth
                )
            }
        }
    }
}

impl Tool {
    pub fn stats(self) -> ToolStats {
        let (damage, swings_per_sec) = match self {
            Tool::Pickaxe => (3.0, 1.6),
            Tool::Hammer => (10.0, 1.0),
            Tool::Axe => (8.0, 1.2),
            Tool::Scythe => (5.0, 1.8),
            Tool::Sword => (6.0, 2.2),
            Tool::Shovel => (2.0, 1.4),
            Tool::Staff => (0.0, 1.0),
            Tool::Rod => (0.0, 1.0),
            Tool::Basket => (0.0, 1.0),
        };
        ToolStats {
            damage,
            swings_per_sec,
        }
    }
}
