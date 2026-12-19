//! Виды блоков: предметы, материалы, рисунок иконок и моделей в руке.

use super::grid::box_ray;
use super::shapes;
use crate::hands::voxel::Vox;
use crate::camp::ore::Mineral;
use crate::inventory::Item;
use crate::pixel_material::{Axis, MaterialDef, Pattern};
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[allow(clippy::enum_variant_names)]
pub enum Block {
    Stone,
    Bricks,
    PalmLog,
    StoneStairs,
    StoneSlab,
    StonePillar,
    BrickStairs,
    BrickSlab,
    BrickPillar,
    Planks,
    PlankStairs,
    PlankSlab,
    PlankPillar,
    Locksmith,
    Kiln,
    StrippedLog,
    Door,
    Trapdoor,
    Glass,
    Pane,
    Curved,
    Chair,
    Table,
    Lamp,
    Roof,
    MapleLog,
    MaplePlanks,
    MapleStairs,
    MapleSlab,
    MaplePillar,
    MapleDoor,
    MapleTrapdoor,
    Blackstone,
    BlackStairs,
    BlackSlab,
    BlackPillar,
    BlackBricks,
    BlackBrickStairs,
    BlackBrickSlab,
    BlackBrickPillar,
    MapleChair,
    MapleTable,
    Pouf,
    PoufBlack,
    PoufGrey,
    PoufRed,
    PoufGreen,
    PoufOrange,
    Tumba,
    TumbaBlack,
    TumbaGrey,
    TumbaRed,
    TumbaGreen,
    TumbaOrange,
    /// Ковёр (верстак: верёвка и ягоды), плоская мебель.
    Rug,
    /// Цвета из цветочных красителей (правки 2026-12-12).
    PoufYellow,
    PoufBlue,
    PoufPink,
    TumbaYellow,
    TumbaBlue,
    TumbaPink,
    /// Краситель из камыша (2026-12-16).
    PoufBrown,
    TumbaBrown,
    /// Новые и декоративные блоки (Update 6.2, этап 3): `slopes`, `decor`, `display`, `GEMS`.
    TileRoof,
    TileOuter,
    TileInner,
    TileRidge,
    ThatchOuter,
    ThatchInner,
    ThatchRidge,
    StoneArch,
    BrickArch,
    BlackArch,
    StoneColumn,
    BlackColumn,
    MapleColumn,
    Bridge,
    StoneBridge,
    Pedestal,
    Frame,
    NoobStatue,
    RubyBlock,
    RubyTile,
    EmeraldBlock,
    EmeraldTile,
    TanzaniteBlock,
    TanzaniteTile,
    BenitoiteBlock,
    BenitoiteTile,
    PainiteBlock,
    PainiteTile,
    LapisBlock,
    LapisTile,
    AmethystBlock,
    AmethystTile,
    AmberBlock,
    AmberTile,
    /// Меторий: в выживании его берёт только шест отладки (`breaking::breakable`).
    Meteor,
}

/// Форма блока.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Form {
    Full,
    Stairs,
    Slab,
    Pillar,
    /// Две клетки рядом (`stations`).
    Station,
    /// Две клетки вверх, полотно на петлях (`doors`).
    Door,
    Trapdoor,
    /// Тонкая панель (`glass`).
    Pane,
    /// Гнутое стекло по двум точкам (`curved_glass`).
    Curve,
    /// Стул и стол: модель на полу (`furniture`).
    Furniture,
    /// Подвесная лампа: модель под потолком.
    Lamp,
    /// Соломенная крыша: скат в общем меше, занятость как у лестницы.
    Roof,
    /// Углы, конёк крыши и арка (`slopes`).
    RoofOuter,
    RoofInner,
    RoofRidge,
    Arch,
    /// Колонна, мост, рамка на стене: модели `decor`.
    Column,
    Bridge,
    Frame,
}

/// Чем блок бьют (`breaking::affinity`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub enum Stuff {
    Stone,
    Wood,
    Hay,
    Glass,
}

impl Block {
    /// Новые — в конец.
    pub const ALL: [Block; 98] = [
        Block::Stone,
        Block::Bricks,
        Block::PalmLog,
        Block::StoneStairs,
        Block::StoneSlab,
        Block::StonePillar,
        Block::BrickStairs,
        Block::BrickSlab,
        Block::BrickPillar,
        Block::Planks,
        Block::PlankStairs,
        Block::PlankSlab,
        Block::PlankPillar,
        Block::Locksmith,
        Block::Kiln,
        Block::StrippedLog,
        Block::Door,
        Block::Trapdoor,
        Block::Glass,
        Block::Pane,
        Block::Curved,
        Block::Chair,
        Block::Table,
        Block::Lamp,
        Block::Roof,
        Block::MapleLog,
        Block::MaplePlanks,
        Block::MapleStairs,
        Block::MapleSlab,
        Block::MaplePillar,
        Block::MapleDoor,
        Block::MapleTrapdoor,
        Block::Blackstone,
        Block::BlackStairs,
        Block::BlackSlab,
        Block::BlackPillar,
        Block::BlackBricks,
        Block::BlackBrickStairs,
        Block::BlackBrickSlab,
        Block::BlackBrickPillar,
        Block::MapleChair,
        Block::MapleTable,
        Block::Pouf,
        Block::PoufBlack,
        Block::PoufGrey,
        Block::PoufRed,
        Block::PoufGreen,
        Block::PoufOrange,
        Block::Tumba,
        Block::TumbaBlack,
        Block::TumbaGrey,
        Block::TumbaRed,
        Block::TumbaGreen,
        Block::TumbaOrange,
        Block::Rug,
        Block::PoufYellow,
        Block::PoufBlue,
        Block::PoufPink,
        Block::TumbaYellow,
        Block::TumbaBlue,
        Block::TumbaPink,
        Block::PoufBrown,
        Block::TumbaBrown,
        Block::TileRoof,
        Block::TileOuter,
        Block::TileInner,
        Block::TileRidge,
        Block::ThatchOuter,
        Block::ThatchInner,
        Block::ThatchRidge,
        Block::StoneArch,
        Block::BrickArch,
        Block::BlackArch,
        Block::StoneColumn,
        Block::BlackColumn,
        Block::MapleColumn,
        Block::Bridge,
        Block::StoneBridge,
        Block::Pedestal,
        Block::Frame,
        Block::NoobStatue,
        Block::RubyBlock,
        Block::RubyTile,
        Block::EmeraldBlock,
        Block::EmeraldTile,
        Block::TanzaniteBlock,
        Block::TanzaniteTile,
        Block::BenitoiteBlock,
        Block::BenitoiteTile,
        Block::PainiteBlock,
        Block::PainiteTile,
        Block::LapisBlock,
        Block::LapisTile,
        Block::AmethystBlock,
        Block::AmethystTile,
        Block::AmberBlock,
        Block::AmberTile,
        Block::Meteor,
    ];

    /// (id, имя, из какого блока сделан, форма).
    fn info(self) -> (&'static str, &'static str, Block, Form) {
        use Form::*;
        match self {
            Block::Stone => ("stoneblock", "Каменный блок", self, Full),
            Block::Bricks => ("stonebricks", "Блок каменного кирпича", self, Full),
            Block::PalmLog => ("palmlog", "Пальмовое бревно", self, Full),
            Block::StoneStairs => ("stonestairs", "Каменные ступени", Block::Stone, Stairs),
            Block::StoneSlab => ("stoneslab", "Каменная плита", Block::Stone, Slab),
            Block::StonePillar => ("stonepillar", "Каменный столб", Block::Stone, Pillar),
            Block::BrickStairs => ("brickstairs", "Кирпичные ступени", Block::Bricks, Stairs),
            Block::BrickSlab => ("brickslab", "Кирпичная плита", Block::Bricks, Slab),
            Block::BrickPillar => ("brickpillar", "Кирпичный столб", Block::Bricks, Pillar),
            Block::Planks => ("palmplanks", "Пальмовые доски", self, Full),
            Block::PlankStairs => ("plankstairs", "Пальмовые ступени", Block::Planks, Stairs),
            Block::PlankSlab => ("plankslab", "Пальмовая плита", Block::Planks, Slab),
            Block::PlankPillar => ("plankpillar", "Пальмовый столб", Block::Planks, Pillar),
            Block::Locksmith => ("locksmith", "Слесарный стол", self, Station),
            Block::Kiln => ("kiln", "Стекольная печь", self, Station),
            Block::StrippedLog => ("strippedlog", "Очищенное бревно", self, Full),
            Block::Door => ("palmdoor", "Пальмовая дверь", Block::Planks, Door),
            Block::Trapdoor => ("palmtrapdoor", "Пальмовый люк", Block::Planks, Trapdoor),
            Block::Glass => ("glassblock", "Стеклянный блок", self, Full),
            Block::Pane => ("glasspanel", "Стеклянная панель", Block::Glass, Pane),
            Block::Curved => ("curvedglass", "Гнутое стекло", Block::Glass, Curve),
            Block::Chair => ("palmchair", "Пальмовый стул", Block::Planks, Furniture),
            Block::Table => ("palmtable", "Пальмовый стол", Block::Planks, Furniture),
            Block::Lamp => ("hanginglamp", "Подвесная лампа", self, Form::Lamp),
            Block::Roof => ("thatchroof", "Соломенная крыша", self, Form::Roof),
            Block::MapleLog => ("maplelog", "Кленовое бревно", self, Full),
            Block::MaplePlanks => ("mapleplanks", "Кленовые доски", self, Full),
            Block::MapleStairs => ("maplestairs", "Кленовые ступени", Block::MaplePlanks, Stairs),
            Block::MapleSlab => ("mapleslab", "Кленовая плита", Block::MaplePlanks, Slab),
            Block::MaplePillar => ("maplepillar", "Кленовый столб", Block::MaplePlanks, Pillar),
            Block::MapleDoor => ("mapledoor", "Кленовая дверь", Block::MaplePlanks, Door),
            Block::MapleTrapdoor => ("mapletrapdoor", "Кленовый люк", Block::MaplePlanks, Trapdoor),
            Block::Blackstone => ("blackstoneblock", "Чернитовый блок", self, Full),
            Block::BlackStairs => ("blackstonestairs", "Чернитовые ступени", Block::Blackstone, Stairs),
            Block::BlackSlab => ("blackstoneslab", "Чернитовая плита", Block::Blackstone, Slab),
            Block::BlackPillar => ("blackstonepillar", "Чернитовый столб", Block::Blackstone, Pillar),
            Block::BlackBricks => ("blackbricks", "Чернитовый кирпич", self, Full),
            Block::BlackBrickStairs => ("blackbrickstairs", "Ступени из чернитового кирпича", Block::BlackBricks, Stairs),
            Block::BlackBrickSlab => ("blackbrickslab", "Плита из чернитового кирпича", Block::BlackBricks, Slab),
            Block::BlackBrickPillar => ("blackbrickpillar", "Столб из чернитового кирпича", Block::BlackBricks, Pillar),
            Block::MapleChair => ("maplechair", "Кленовый стул", Block::MaplePlanks, Furniture),
            Block::MapleTable => ("mapletable", "Кленовый стол", Block::MaplePlanks, Furniture),
            Block::Pouf => ("pouf", "Пуфик", Block::Roof, Furniture),
            Block::PoufBlack => ("poufblack", "Чёрный пуфик", Block::Roof, Furniture),
            Block::PoufGrey => ("poufgrey", "Серый пуфик", Block::Roof, Furniture),
            Block::PoufRed => ("poufred", "Красный пуфик", Block::Roof, Furniture),
            Block::PoufGreen => ("poufgreen", "Зелёный пуфик", Block::Roof, Furniture),
            Block::PoufOrange => ("pouforange", "Оранжевый пуфик", Block::Roof, Furniture),
            Block::Tumba => ("roundstand", "Круглая тумба", Block::Stone, Furniture),
            Block::TumbaBlack => ("roundstandblack", "Чёрная тумба", Block::Stone, Furniture),
            Block::TumbaGrey => ("roundstandgrey", "Серая тумба", Block::Stone, Furniture),
            Block::TumbaRed => ("roundstandred", "Красная тумба", Block::Stone, Furniture),
            Block::TumbaGreen => ("roundstandgreen", "Зелёная тумба", Block::Stone, Furniture),
            Block::TumbaOrange => ("roundstandorange", "Оранжевая тумба", Block::Stone, Furniture),
            Block::Rug => ("rug", "Ковёр", Block::Roof, Furniture),
            Block::PoufYellow => ("poufyellow", "Жёлтый пуфик", Block::Roof, Furniture),
            Block::PoufBlue => ("poufblue", "Синий пуфик", Block::Roof, Furniture),
            Block::PoufPink => ("poufpink", "Розовый пуфик", Block::Roof, Furniture),
            Block::TumbaYellow => ("roundstandyellow", "Жёлтая тумба", Block::Stone, Furniture),
            Block::TumbaBlue => ("roundstandblue", "Синяя тумба", Block::Stone, Furniture),
            Block::TumbaPink => ("roundstandpink", "Розовая тумба", Block::Stone, Furniture),
            Block::PoufBrown => ("poufbrown", "Коричневый пуфик", Block::Roof, Furniture),
            Block::TumbaBrown => ("roundstandbrown", "Коричневая тумба", Block::Stone, Furniture),
            Block::TileRoof => ("tileroof", "Черепичная крыша", self, Form::Roof),
            Block::TileOuter => ("tileroofouter", "Внешний угол черепичной крыши", Block::TileRoof, RoofOuter),
            Block::TileInner => ("tileroofinner", "Внутренний угол черепичной крыши", Block::TileRoof, RoofInner),
            Block::TileRidge => ("tileroofridge", "Конёк черепичной крыши", Block::TileRoof, RoofRidge),
            Block::ThatchOuter => ("thatchouter", "Внешний угол соломенной крыши", Block::Roof, RoofOuter),
            Block::ThatchInner => ("thatchinner", "Внутренний угол соломенной крыши", Block::Roof, RoofInner),
            Block::ThatchRidge => ("thatchridge", "Конёк соломенной крыши", Block::Roof, RoofRidge),
            Block::StoneArch => ("stonearch", "Каменная арка", Block::Stone, Arch),
            Block::BrickArch => ("brickarch", "Кирпичная арка", Block::Bricks, Arch),
            Block::BlackArch => ("blackstonearch", "Чернитовая арка", Block::Blackstone, Arch),
            Block::StoneColumn => ("stonecolumn", "Каменная колонна", Block::Stone, Column),
            Block::BlackColumn => ("blackstonecolumn", "Чернитовая колонна", Block::Blackstone, Column),
            Block::MapleColumn => ("maplecolumn", "Кленовая колонна", Block::MaplePlanks, Column),
            Block::Bridge => ("palmbridge", "Пальмовый мост", Block::Planks, Form::Bridge),
            Block::StoneBridge => ("stonebridge", "Каменный мост", Block::Stone, Form::Bridge),
            Block::Pedestal => ("pedestal", "Пьедестал", Block::Stone, Furniture),
            Block::Frame => ("itemframe", "Рамка", Block::Planks, Form::Frame),
            Block::NoobStatue => ("noobstatue", "Статуя нуба", Block::Stone, Furniture),
            Block::RubyBlock => ("rubyblock", "Рубиновый блок", self, Full),
            Block::RubyTile => ("rubytile", "Рубиновая плитка", Block::RubyBlock, Slab),
            Block::EmeraldBlock => ("emeraldblock", "Изумрудный блок", self, Full),
            Block::EmeraldTile => ("emeraldtile", "Изумрудная плитка", Block::EmeraldBlock, Slab),
            Block::TanzaniteBlock => ("tanzaniteblock", "Танзанитовый блок", self, Full),
            Block::TanzaniteTile => ("tanzanitetile", "Танзанитовая плитка", Block::TanzaniteBlock, Slab),
            Block::BenitoiteBlock => ("benitoiteblock", "Бенитоитовый блок", self, Full),
            Block::BenitoiteTile => ("benitoitetile", "Бенитоитовая плитка", Block::BenitoiteBlock, Slab),
            Block::PainiteBlock => ("painiteblock", "Пейнитовый блок", self, Full),
            Block::PainiteTile => ("painitetile", "Пейнитовая плитка", Block::PainiteBlock, Slab),
            Block::LapisBlock => ("lapisblock", "Лазуритовый блок", self, Full),
            Block::LapisTile => ("lapistile", "Лазуритовая плитка", Block::LapisBlock, Slab),
            Block::AmethystBlock => ("amethystblock", "Аметистовый блок", self, Full),
            Block::AmethystTile => ("amethysttile", "Аметистовая плитка", Block::AmethystBlock, Slab),
            Block::AmberBlock => ("amberblock", "Янтарный блок", self, Full),
            Block::AmberTile => ("ambertile", "Янтарная плитка", Block::AmberBlock, Slab),
            Block::Meteor => ("metorium", "Меторий", self, Full),
        }
    }

    pub fn id(self) -> &'static str {
        self.info().0
    }

    pub fn from_id(id: &str) -> Option<Block> {
        Block::ALL.into_iter().find(|b| b.id() == id)
    }

    pub fn name(self) -> &'static str {
        self.info().1
    }

    /// Блок того же вещества: от него рисунок, цвета, прочность.
    pub fn base(self) -> Block {
        self.info().2
    }

    pub fn form(self) -> Form {
        self.info().3
    }

    pub fn station(self) -> bool {
        self.form() == Form::Station
    }

    /// Дверь или люк.
    pub fn hinged(self) -> bool {
        matches!(self.form(), Form::Door | Form::Trapdoor)
    }

    /// Стул, стол или лампа (`furniture`).
    pub fn furniture(self) -> bool {
        matches!(self.form(), Form::Furniture | Form::Lamp | Form::Column | Form::Bridge | Form::Frame)
    }

    /// Скат, угол, конёк или арка: рисует `slopes`, соседние грани не прячет.
    pub fn sloped(self) -> bool {
        matches!(self.form(), Form::Roof | Form::RoofOuter | Form::RoofInner | Form::RoofRidge | Form::Arch)
    }

    /// Строительная деталь, хоть и отдельной моделью (в каталоге — с блоками, а не с мебелью).
    pub fn structural(self) -> bool {
        matches!(self.form(), Form::Column | Form::Bridge)
    }

    /// Блок из минерала: какого и плитка ли это.
    pub fn gem(self) -> Option<(Mineral, bool)> {
        GEMS.iter().find_map(|g| if g.1 == self { Some((g.0, false)) } else if g.2 == self { Some((g.0, true)) } else { None })
    }

    /// Рисуется отдельной моделью, а не общим мешем.
    pub fn modeled(self) -> bool {
        self.station() || self.hinged() || self.furniture()
    }

    /// Тело и луч — по своим коробкам (`Part::boxes`), а не по маске октантов.
    pub fn boxed(self) -> bool {
        self.hinged() || self.thin() || self.furniture()
    }

    /// Тонкое стекло: рисуется в общем меше, но не по маске.
    pub fn thin(self) -> bool {
        matches!(self.form(), Form::Pane | Form::Curve)
    }

    /// Бревно: кладётся вдоль любой оси.
    fn log(self) -> bool {
        matches!(self, Block::PalmLog | Block::StrippedLog | Block::MapleLog)
    }

    pub fn stuff(self) -> Stuff {
        match self.base() {
            Block::PalmLog | Block::StrippedLog | Block::Planks | Block::Locksmith | Block::MapleLog | Block::MaplePlanks => Stuff::Wood,
            Block::Glass | Block::Lamp => Stuff::Glass,
            Block::Roof => Stuff::Hay,
            _ => Stuff::Stone,
        }
    }

    /// Сколько ударов нужным инструментом без улучшений.
    pub fn hp(self) -> f32 {
        if self.stuff() == Stuff::Glass {
            return 1.0;
        }
        // Чернит крепче обычного камня.
        let full = match self.base() {
            Block::Bricks | Block::Blackstone => 4.0,
            Block::BlackBricks => 5.0,
            _ => 3.0,
        };
        match self.form() {
            Form::Full | Form::Stairs | Form::Station => full,
            Form::Slab | Form::Pillar | Form::Door | Form::Trapdoor | Form::Pane | Form::Curve | Form::Furniture | Form::Lamp | Form::Roof | Form::RoofOuter | Form::RoofInner | Form::RoofRidge | Form::Arch | Form::Column | Form::Bridge | Form::Frame => full - 1.0,
        }
    }

    /// Имя материала в `PixelMaterials` и ось узора.
    pub fn material(self, orient: u16) -> (&'static str, Axis) {
        if let Some((m, tile)) = self.gem() {
            let g = GEMS.iter().find(|g| g.0 == m).unwrap_or(&GEMS[0]);
            return (if tile { g.4 } else { g.3 }, Axis::Y);
        }
        match self.base() {
            Block::Meteor => ("build_meteor", Axis::Y),
            Block::TileRoof => ("build_shingle", Axis::Y),
            Block::Planks => ("build_planks", Axis::Y),
            Block::Glass => (super::glass::NAME, Axis::Y),
            Block::Roof => ("build_thatch", Axis::Y),
            Block::Bricks => ("build_bricks", Axis::Y),
            Block::MaplePlanks => ("build_maple_planks", Axis::Y),
            Block::Blackstone => ("build_blackstone", Axis::Y),
            Block::BlackBricks => ("build_black_bricks", Axis::Y),
            Block::MapleLog => ("build_maple_log", [Axis::X, Axis::Y, Axis::Z][orient as usize % 3]),
            Block::PalmLog => ("build_palm_log", [Axis::X, Axis::Y, Axis::Z][orient as usize % 3]),
            Block::StrippedLog => ("build_stripped", [Axis::X, Axis::Y, Axis::Z][orient as usize % 3]),
            _ => ("build_stone", Axis::Y),
        }
    }

    /// Занятые октанты и поворот: `normal` — грань, к которой прикладывают, `at` — точка прицела
    /// в клетке (0..1), `facing` — куда смотрит игрок, `turns` — сколько раз нажата V.
    pub fn pose(self, normal: Vec3, at: Vec3, facing: Vec3, turns: u16) -> (u8, u16) {
        let n = normal.abs();
        let high = at.y >= 0.5;
        match self.form() {
            Form::Full if self.log() => {
                let axis = if n.y >= n.x && n.y >= n.z {
                    1
                } else if n.x >= n.z {
                    0
                } else {
                    2
                };
                (shapes::FULL, (axis + turns) % 3)
            }
            Form::Full => (shapes::FULL, 1),
            Form::Slab => (if high { shapes::SLAB_HIGH } else { shapes::SLAB_LOW }, 1),
            Form::Pillar => {
                let q = u8::from(at.x >= 0.5) | u8::from(at.z >= 0.5) << 1;
                (shapes::pillar(q), u16::from(q))
            }
            // Поперёк взгляда.
            Form::Pane => (shapes::FULL, if (quarter(facing) + turns) % 2 == 1 { super::glass::ALONG_Z } else { 0 }),
            Form::Curve => (shapes::FULL, 0),
            // Лицом к игроку.
            Form::Station => (shapes::FULL, (quarter(facing) + turns) % 4),
            f @ (Form::Door | Form::Trapdoor) => (shapes::FULL, super::doors::orient(f, normal, at, (quarter(facing) + turns) % 4)),
            Form::Furniture | Form::Lamp => (shapes::FULL, (quarter(facing) + turns) % 4),
            Form::Bridge => (shapes::FULL, (quarter(facing) + turns) % 4),
            Form::Column => (shapes::FULL, 0),
            // Спиной к стене, к которой прикладывают.
            Form::Frame => (shapes::FULL, if n.x.max(n.z) > n.y { quarter(-normal) } else { quarter(facing) }),
            // Конёк — поперёк взгляда, как скаты под ним; арка опирается на дальнюю сторону.
            f @ (Form::RoofRidge | Form::Arch) => {
                let rot = (quarter(facing) + turns) % 4;
                (super::slopes::mask(f, rot as u8, false), rot)
            }
            f @ (Form::RoofOuter | Form::RoofInner) => {
                let rot = (quarter(facing) + turns) % 4;
                let flip = if n.y > 0.5 { normal.y < 0.0 } else { high };
                (super::slopes::mask(f, rot as u8, flip), rot | u16::from(flip) << 2)
            }
            // Крыша — как лестница.
            Form::Stairs | Form::Roof => {
                // Высокая сторона — дальняя от игрока.
                let rot = (quarter(facing) + turns) % 4;
                // Сверху на грани — обычная, снизу — перевёрнутая, сбоку решает половина.
                let flip = if n.y > 0.5 { normal.y < 0.0 } else { high };
                (shapes::stairs(rot as u8, flip), rot | u16::from(flip) << 2)
            }
        }
    }

    /// Крутится ли клавишей V.
    pub fn turns(self) -> bool {
        self.log() || matches!(self.form(), Form::Stairs | Form::Station | Form::Door | Form::Trapdoor | Form::Pane | Form::Curve | Form::Furniture | Form::Bridge) || self.sloped()
    }

    /// Коробки для иконки и модели в руке (клетка 0..1).
    fn boxes(self) -> Vec<(Vec3, Vec3)> {
        match self.form() {
            Form::Full | Form::Station | Form::Door | Form::Trapdoor | Form::Furniture | Form::Lamp | Form::Column | Form::Bridge | Form::Frame => shapes::boxes(shapes::FULL),
            Form::Pane => vec![(Vec3::new(0.0, 0.0, 0.4), Vec3::new(1.0, 1.0, 0.6))],
            // Г со скошенным углом.
            Form::Curve => [(0.0, 0.2, 0.4, 0.4), (0.4, 0.3, 0.6, 0.5), (0.5, 0.4, 0.7, 0.6), (0.6, 0.6, 0.8, 1.0)]
                .map(|(x, z, a, b)| (Vec3::new(x, 0.0, z), Vec3::new(a, 1.0, b)))
                .to_vec(),
            Form::Slab => vec![(Vec3::new(0.0, 0.2, 0.0), Vec3::new(1.0, 0.7, 1.0))],
            Form::Stairs | Form::Roof | Form::RoofOuter | Form::RoofInner | Form::RoofRidge | Form::Arch => shapes::boxes(shapes::stairs(1, false)),
            Form::Pillar => vec![(Vec3::new(0.3, 0.0, 0.3), Vec3::new(0.7, 1.0, 0.7))],
        }
    }

    /// Цвета пыли и осколков.
    pub fn colors(self) -> Vec<[f32; 3]> {
        // Пуфик и тумба: пыль цвета ткани или камня.
        if let Some(c) = super::furniture::tint(self) {
            return vec![c, super::furniture::shade(c, 0.8), super::furniture::shade(c, 1.12)];
        }
        if let Some((m, _)) = self.gem() {
            return gem_tones(m)[1..].to_vec();
        }
        if self == Block::NoobStatue {
            return vec![[0.96, 0.80, 0.19], [0.02, 0.33, 0.75], [0.56, 0.57, 0.60]];
        }
        match self.base() {
            Block::Meteor => vec![[0.20, 0.20, 0.22], [0.32, 0.32, 0.35], [0.49, 0.42, 0.80]],
            Block::TileRoof => vec![[0.75, 0.35, 0.23], [0.60, 0.25, 0.16], [0.86, 0.49, 0.33]],
            Block::Planks => vec![[0.80, 0.60, 0.36], [0.62, 0.43, 0.24], [0.47, 0.31, 0.17]],
            Block::StrippedLog => vec![[0.89, 0.73, 0.50], [0.81, 0.62, 0.40], [0.66, 0.48, 0.29]],
            Block::Glass => vec![[0.77, 0.90, 0.95], [0.62, 0.84, 0.93], [0.95, 1.0, 1.0]],
            Block::Kiln => vec![[0.64, 0.33, 0.24], [0.46, 0.24, 0.18], [0.33, 0.28, 0.27]],
            Block::Roof => vec![[0.89, 0.78, 0.42], [0.79, 0.64, 0.26], [0.66, 0.51, 0.18]],
            Block::Lamp => vec![[1.0, 0.84, 0.52], [0.30, 0.31, 0.35], [0.85, 0.66, 0.24]],
            Block::Stone => vec![[0.56, 0.57, 0.60], [0.44, 0.45, 0.49]],
            Block::Bricks => vec![[0.48, 0.48, 0.53], [0.34, 0.34, 0.39]],
            Block::MaplePlanks => vec![[0.89, 0.60, 0.35], [0.78, 0.45, 0.25], [0.64, 0.33, 0.19]],
            Block::MapleLog => vec![[0.44, 0.33, 0.25], [0.33, 0.24, 0.18], [0.92, 0.70, 0.48]],
            Block::Blackstone => vec![[0.23, 0.23, 0.27], [0.15, 0.15, 0.18], [0.32, 0.32, 0.37]],
            Block::BlackBricks => vec![[0.20, 0.20, 0.24], [0.11, 0.11, 0.14]],
            _ => vec![[0.66, 0.46, 0.28], [0.45, 0.30, 0.18], [0.86, 0.68, 0.42]],
        }
    }

    /// Тексель 16×16 на грани (`top` — верх или торец): для иконки и модели в руке.
    /// Повторяет узор шейдера `pixel_surface.wesl`.
    pub fn texel(self, x: i32, y: i32, top: bool) -> [f32; 3] {
        let h = noise(x, y, self.base() as i32);
        if let Some((m, tile)) = self.gem() {
            let v = gem_variant(m);
            if !tile && v > 0 && (2..14).contains(&x) && (2..14).contains(&y) {
                return gem_tones(m)[gem_figure(v, x, y, h)];
            }
            return gem_texel(x, y, h, gem_tones(m), tile);
        }
        match self.base() {
            Block::Meteor => {
                let w = noise(x / 3, y / 3, 83);
                if h > 0.96 { [0.62, 0.54, 0.95] } else if noise((x + y) / 4, (x - y) / 5, 87) < 0.16 { [0.12, 0.12, 0.13] } else if w > 0.5 { [0.33, 0.33, 0.35] } else { [0.24, 0.24, 0.26] }
            }
            Block::TileRoof => shingle(x, y),
            Block::Planks => planks(x, y, h, PALM_PLANKS),
            Block::MaplePlanks => planks(x, y, h, MAPLE_PLANKS),
            Block::Glass => {
                let k = x + y;
                if x == 0 || y == 0 || x == 15 || y == 15 {
                    [0.80, 0.93, 0.97]
                } else if (k == 9 || k == 10 || k == 13) && y < 9 {
                    [0.92, 0.99, 1.0]
                } else {
                    [0.56, 0.79, 0.90]
                }
            }
            Block::Stone => stone(x, y, h, STONE),
            Block::Blackstone => stone(x, y, h, BLACKSTONE),
            Block::Bricks => bricks(x, y, h, BRICKS),
            Block::BlackBricks => bricks(x, y, h, BLACK_BRICKS),
            Block::PalmLog if top => rings(x, y, [[0.36, 0.23, 0.13], [0.70, 0.50, 0.29], [0.84, 0.65, 0.40]]),
            Block::MapleLog if top => rings(x, y, [[0.33, 0.24, 0.18], [0.80, 0.55, 0.34], [0.92, 0.70, 0.48]]),
            Block::StrippedLog if top => rings(x, y, [[0.66, 0.48, 0.29], [0.81, 0.62, 0.40], [0.89, 0.73, 0.50]]),
            // Волокна вдоль ствола, без коры.
            Block::StrippedLog => match noise(x, y / 5, 31) {
                v if v < 0.12 => [0.66, 0.48, 0.29],
                v if v < 0.35 => [0.73, 0.54, 0.33],
                v if v > 0.8 => [0.89, 0.73, 0.50],
                _ => [0.81, 0.62, 0.40],
            },
            // Кора клёна: серо-бурые продольные борозды.
            Block::MapleLog => match (x + (noise(x, y / 4, 17) * 2.0) as i32).rem_euclid(4) {
                0 => [0.26, 0.19, 0.14],
                1 if h > 0.6 => [0.52, 0.40, 0.31],
                _ if h < 0.2 => [0.33, 0.24, 0.18],
                _ => [0.44, 0.33, 0.25],
            },
            _ => {
                // Кольца коры со сколами, как у пальм.
                let shift = (noise(x / 2, 3, 9) * 2.0) as i32;
                match (y + shift).rem_euclid(4) {
                    0 => [0.36, 0.23, 0.13],
                    1 if h > 0.5 => [0.66, 0.46, 0.28],
                    _ if h < 0.2 => [0.45, 0.30, 0.18],
                    _ => [0.56, 0.38, 0.22],
                }
            }
        }
    }
}

/// Минерал, блок, плитка и имена их материалов. Цвета — палитра самого кристалла (`camp::gems::palette`).
pub const GEMS: [(Mineral, Block, Block, &str, &str); 8] = [
    (Mineral::Ruby, Block::RubyBlock, Block::RubyTile, "build_gem_ruby", "build_tile_ruby"),
    (Mineral::Emerald, Block::EmeraldBlock, Block::EmeraldTile, "build_gem_emerald", "build_tile_emerald"),
    (Mineral::Tanzanite, Block::TanzaniteBlock, Block::TanzaniteTile, "build_gem_tanzanite", "build_tile_tanzanite"),
    (Mineral::Benitoite, Block::BenitoiteBlock, Block::BenitoiteTile, "build_gem_benitoite", "build_tile_benitoite"),
    (Mineral::Painite, Block::PainiteBlock, Block::PainiteTile, "build_gem_painite", "build_tile_painite"),
    (Mineral::Lapis, Block::LapisBlock, Block::LapisTile, "build_gem_lapis", "build_tile_lapis"),
    (Mineral::Amethyst, Block::AmethystBlock, Block::AmethystTile, "build_gem_amethyst", "build_tile_amethyst"),
    (Mineral::Amber, Block::AmberBlock, Block::AmberTile, "build_gem_amber", "build_tile_amber"),
];

/// Узор на площадке блока: 0 — гладкая, 1 — ромбы, 2 — звезда, 3 — ёлочка, 4 — кольца, 5 — треугольник.
fn gem_variant(m: Mineral) -> u32 {
    match m {
        Mineral::Emerald => 1,
        Mineral::Lapis => 2,
        Mineral::Amethyst => 3,
        Mineral::Amber => 4,
        Mineral::Benitoite => 5,
        _ => 0,
    }
}

/// Тон узора `v` в текселе 16×16 (y вниз); то же в `gem_figure` шейдера.
fn gem_figure(v: u32, x: i32, y: i32, h: f32) -> usize {
    let (px, py) = (if x < 8 { 7 - x } else { x - 8 }, if y < 8 { 7 - y } else { y - 8 });
    let up = 15 - y;
    match v {
        1 => [3, 3, 2, 1, 1, 3, 0, 1, 1, 2, 2, 2, 2, 2, 2][(px + py) as usize],
        2 if px == 0 && py < 6 || py == 0 && px < 6 || px == py && px < 4 => 3,
        2 if px + py < 4 => 2,
        2 => if h > 0.92 { 3 } else { 1 },
        3 => [3, 2, 1, 0][(up + px).rem_euclid(4) as usize],
        4 => {
            let r = ((x as f32 - 6.5).powi(2) + (up as f32 - 8.5).powi(2)).sqrt();
            if r < 1.6 { 3 } else { [2, 1, 1][r as usize % 3] }
        }
        _ => {
            let (row, half) = (up - 3, (12 - up) / 2);
            if row < 0 || up > 12 || px > half { 1 } else if px == half || row == 0 { 3 } else { 2 }
        }
    }
}

/// Глубокая тень, середина, свет, блик.
fn gem_tones(m: Mineral) -> [Rgb; 4] {
    crate::camp::gems::palette(m).map(|c| [c >> 16 & 255, c >> 8 & 255, c & 255].map(|v| v as f32 / 255.0))
}

/// Огранка: фаска по краю, четыре скошенные грани и плоская площадка с косым бликом (у плитки — четыре таких камня).
fn gem_texel(x: i32, y: i32, h: f32, c: [Rgb; 4], tile: bool) -> Rgb {
    let n = if tile { 8 } else { 16 };
    let (x, y) = (x.rem_euclid(n), y.rem_euclid(n));
    let (a, b) = (x.min(n - 1 - x), y.min(n - 1 - y));
    let mix = |p: Rgb, q: Rgb, t: f32| [0, 1, 2].map(|k| p[k] + (q[k] - p[k]) * t);
    if a == 0 || b == 0 {
        return c[0];
    }
    if a.min(b) < n / 4 {
        // Верхняя грань светлая, нижняя тёмная, бока средние.
        return if b <= a && y < n / 2 { mix(c[2], c[3], 0.25) } else if b <= a { mix(c[0], c[1], 0.5) } else if x < n / 2 { c[2] } else { mix(c[0], c[1], 0.8) };
    }
    let d = (x + y - n) + n / 8;
    if d == 0 || (!tile && d == 2) { mix(c[2], c[3], 0.7) } else if h > 0.85 { c[2] } else { c[1] }
}

/// Черепица: чешуйки по четыре в ряд, ряды со сдвигом, под каждой тень.
fn shingle(x: i32, y: i32) -> Rgb {
    let (row, fy) = (y / 4, y % 4);
    let fx = (x + row % 2 * 2).rem_euclid(4);
    let id = noise((x + row % 2 * 2) / 4, row, 71);
    if fy == 3 && (fx == 0 || fx == 3) || fy == 0 && fx != 0 && fx != 3 {
        [0.36, 0.13, 0.09]
    } else if fy == 2 {
        [0.86, 0.49, 0.33]
    } else if id < 0.3 {
        [0.60, 0.25, 0.16]
    } else {
        [0.75, 0.35, 0.23]
    }
}

type Rgb = [f32; 3];
/// Щель, тёмные волокна, светлая кромка, доска.
pub const PALM_PLANKS: [Rgb; 4] = [[0.42, 0.28, 0.15], [0.62, 0.43, 0.24], [0.86, 0.67, 0.42], [0.76, 0.56, 0.33]];
pub const MAPLE_PLANKS: [Rgb; 4] = [[0.43, 0.20, 0.12], [0.64, 0.33, 0.19], [0.92, 0.62, 0.37], [0.80, 0.47, 0.26]];
/// Кромка, тёмные пятна, светлые крапинки, основа.
const STONE: [Rgb; 4] = [[0.40, 0.41, 0.45], [0.48, 0.49, 0.53], [0.66, 0.67, 0.70], [0.56, 0.57, 0.60]];
const BLACKSTONE: [Rgb; 4] = [[0.11, 0.11, 0.14], [0.17, 0.17, 0.20], [0.34, 0.34, 0.40], [0.23, 0.23, 0.27]];
/// Раствор, фаска, тёмный, кирпич.
const BRICKS: [Rgb; 4] = [[0.20, 0.20, 0.25], [0.52, 0.52, 0.57], [0.36, 0.36, 0.41], [0.43, 0.43, 0.48]];
const BLACK_BRICKS: [Rgb; 4] = [[0.06, 0.06, 0.08], [0.30, 0.30, 0.36], [0.14, 0.14, 0.17], [0.19, 0.19, 0.23]];

/// Четыре доски в ряд, стык торцов со сдвигом.
fn planks(x: i32, y: i32, h: f32, c: [Rgb; 4]) -> Rgb {
    let (row, fy) = (y / 4, y % 4);
    if fy == 3 || x == [3, 11, 7, 14][row as usize & 3] {
        c[0]
    } else if noise(x / 4, y, 11) < 0.25 {
        c[1]
    } else if fy == 0 && h > 0.3 {
        c[2]
    } else {
        c[3]
    }
}

fn stone(x: i32, y: i32, h: f32, c: [Rgb; 4]) -> Rgb {
    if x == 0 || y == 0 || x == 15 || y == 15 {
        c[0]
    } else if h < 0.22 {
        c[1]
    } else if h > 0.88 {
        c[2]
    } else {
        c[3]
    }
}

fn bricks(x: i32, y: i32, h: f32, c: [Rgb; 4]) -> Rgb {
    let (row, fy) = (y / 4, y % 4);
    let fx = (x + row % 2 * 4).rem_euclid(8);
    if fy == 3 || fx == 7 {
        c[0]
    } else if fy == 0 || fx == 0 {
        c[1]
    } else if h < 0.2 {
        c[2]
    } else {
        c[3]
    }
}

/// Торец бревна: кора по краю, кольца через одно.
fn rings(x: i32, y: i32, c: [Rgb; 3]) -> Rgb {
    match (x as f32 - 7.5).abs().max((y as f32 - 7.5).abs()) as i32 {
        7 => c[0],
        r if r % 2 == 1 => c[1],
        _ => c[2],
    }
}

/// Куда смотрит игрок: −Z, −X, +Z, +X.
pub fn quarter(facing: Vec3) -> u16 {
    match (facing.x.abs() > facing.z.abs(), facing.x > 0.0, facing.z > 0.0) {
        (false, _, false) => 0,
        (true, false, _) => 1,
        (false, _, true) => 2,
        (true, true, _) => 3,
    }
}

pub fn noise(x: i32, y: i32, s: i32) -> f32 {
    let mut h = (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263) ^ s.wrapping_mul(1_274_126_177)) as u32;
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xffff) as f32 / 65536.0
}

/// Материалы построек (можно перекрыть строкой в materials.ron).
pub fn materials() -> Vec<(&'static str, MaterialDef)> {
    let def = |pattern, tones: &[&str]| MaterialDef {
        pattern,
        tones: tones.iter().map(|t| t.to_string()).collect(),
        // Узоры построек считаются в клетках: здесь клеток на метр.
        freq: 1.0 / super::grid::CELL,
        density: None,
        edge: None,
        edge_threshold: 0.3,
        fog_color: Some("#a8dcf0".into()),
        fog: false,
        // Чуть светлее улицы: в шахте свет слабый, а материал один.
        light: 1.2,
        variant: 0,
    };
    let mut list = vec![
        // Кромка, тёмные пятна, основа, светлые крапинки.
        ("build_stone", def(Pattern::Slab, &["#66686f", "#7a7c84", "#8f919a", "#a8abb2"])),
        // Раствор, тёмный, основа, светлая фаска.
        ("build_bricks", def(Pattern::Brick, &["#343440", "#5c5c69", "#6e6e7b", "#868692"])),
        // Щель, тёмные волокна, доска, светлая кромка.
        ("build_planks", def(Pattern::Planks, &["#6b4726", "#9e6e3d", "#c28f54", "#dbab6b"])),
        // Борозда, тёмная кора, кора, светлая кора (она же светлое кольцо торца).
        ("build_palm_log", def(Pattern::Bark, &["#5c3b21", "#744d2e", "#8f6138", "#d6a666"])),
        // Щели, тёмные волокна, древесина, светлые волокна (и кольца торца).
        ("build_stripped", def(Pattern::Stripped, &["#a87a4a", "#ba8a54", "#cf9e66", "#e3ba80"])),
        // Тень под рядом, тёмные стебли, солома, светлые стебли.
        ("build_thatch", def(Pattern::Thatch, &["#6e5020", "#9c7a2e", "#c4a043", "#e2c76c"])),
        // Клён: тёплые рыжие доски, кора серо-бурая, торец светлый.
        ("build_maple_planks", def(Pattern::Planks, &["#6e3420", "#a4552f", "#cc7a44", "#e89f63"])),
        ("build_maple_log", def(Pattern::Bark, &["#3a2a1f", "#54402f", "#705540", "#ebb57d"])),
        // Чернит: почти чёрный камень, светлые крапинки чуть синеватые.
        ("build_blackstone", def(Pattern::Slab, &["#1c1c22", "#26262e", "#33333c", "#4d4d59"])),
        ("build_black_bricks", def(Pattern::Brick, &["#0f0f13", "#1f1f26", "#2a2a33", "#3d3d48"])),
        // Трещины, тёмная порода, светлее, искры.
        ("build_meteor", def(Pattern::Meteor, &["#1d1d20", "#3d3d42", "#54545a", "#a48cff"])),
        // Тень под чешуйкой, тёмная, основа, светлый край.
        ("build_shingle", def(Pattern::Shingle, &["#5c2117", "#994029", "#bf593b", "#db7d54"])),
    ];
    for (m, _, _, block, tile) in GEMS {
        let tones = crate::camp::gems::palette(m).map(|c| format!("#{c:06x}"));
        let tones = [0, 1, 2, 3].map(|k| tones[k].as_str());
        list.push((block, MaterialDef { variant: gem_variant(m), ..def(Pattern::Gem, &tones) }));
        list.push((tile, def(Pattern::GemTile, &tones)));
    }
    list
}

/// Модель в руке: уменьшенный блок.
pub fn vox(block: Block) -> Vox {
    if block.station() {
        return super::stations::model(block).halved().shifted(IVec3::new(-6, -2, -3));
    }
    // Лампа меньше клетки: уменьшенной вдвое она теряла половину прутьев и стёкол.
    if block == Block::Lamp {
        return super::furniture::model(block).shifted(IVec3::new(-8, -5, -8));
    }
    if block.furniture() || block.sloped() {
        return super::furniture::model(block).halved().shifted(IVec3::new(-4, -2, -4));
    }
    if block.hinged() {
        let by = if block.form() == Form::Door { IVec3::new(-4, -4, -1) } else { IVec3::new(-4, 0, -4) };
        return super::doors::model(block).halved().shifted(by);
    }
    let mut m = Vox::default();
    let t = |v: i32| ((v as f32 + 0.5) * 1.6) as i32;
    for (lo, hi) in block.boxes() {
        let at = IVec3::new(5, 3, 5);
        let (a, b) = ((lo * 10.0).round().as_ivec3() - at, (hi * 10.0).round().as_ivec3() - at - 1);
        m.block(a, b, |p| {
            let (x, y, z) = (t(p.x + 5), t(6 - p.y), t(p.z + 5));
            if p.y == a.y || p.y == b.y {
                block.texel(x, z, true)
            } else if p.x == a.x || p.x == b.x {
                block.texel(z, y, false)
            } else {
                block.texel(x, y, false)
            }
        });
    }
    m
}

const ICON: usize = 24;

/// Модель на иконке: спереди, чуть сверху и справа, луч идёт по кубикам. `scale` — кубиков в пикселе, `mid` — что в середине.
fn model_pixel(m: &Vox, scale: f32, mid: Vec3, x: f32, y: f32) -> Option<[f32; 3]> {
    let dir = Vec3::new(-0.35, -0.75, -1.0);
    let start = Vec3::new((x - 12.0) * scale, (12.0 - y) * scale, 0.0) + mid - dir * 22.0;
    let mut last = IVec3::MIN;
    for k in 0..440 {
        let p = (start + dir * k as f32 * 0.1).floor().as_ivec3();
        if p != last
            && let Some(c) = m.get(p)
        {
            let k = if last.y > p.y { 1.12 } else if last.x > p.x { 0.64 } else { 0.9 };
            return Some(c.map(|v| v * k));
        }
        last = p;
    }
    None
}

/// Иконка 24×24: форма в изометрии, верх светлый, правый бок тёмный, обводка — тёмный тон соседа.
pub fn icon(block: Block) -> Image {
    let model = match block.form() {
        Form::Station => Some((super::stations::model(block), 1.32, Vec3::new(13.0, 8.98, 6.5))),
        Form::Door => Some((super::doors::model(block), 1.5, Vec3::new(8.0, 16.0, 1.5))),
        Form::Trapdoor => Some((super::doors::model(block), 1.0, Vec3::new(8.0, 1.5, 8.0))),
        _ if block.furniture() || block.sloped() => Some((super::furniture::model(block), 0.95, Vec3::new(8.0, 8.0, 8.0))),
        _ => None,
    };
    let mut px = vec![[0.0f32; 4]; ICON * ICON];
    for y in 0..ICON {
        for x in 0..ICON {
            if let Some((m, scale, mid)) = &model {
                if let Some(c) = model_pixel(m, *scale, *mid, x as f32 + 0.5, y as f32 + 0.5) {
                    px[y * ICON + x] = [c[0], c[1], c[2], 1.0];
                }
                continue;
            }
            // Куб на экране: половина ширины 10, высота боков 11. Луч от зрителя по осям клетки.
            let (fx, fy) = (x as f32 + 0.5 - 12.0, y as f32 + 0.5 - 1.5);
            let u = fx / 10.0;
            let to_eye = Vec3::new(1.0, 10.0 / 11.0, 1.0);
            let o = Vec3::new(u, 1.0 - (fy - 5.0 * u) / 11.0, 0.0) + to_eye * 4.0;
            let hit = block
                .boxes()
                .into_iter()
                .filter_map(|(lo, hi)| box_ray(o, -to_eye, lo, hi))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let tex = |v: f32| ((v * 16.0) as i32).clamp(0, 15);
            let c = hit.map(|(t, n)| {
                let p = o - to_eye * t;
                if n.y > 0.5 {
                    (block.texel(tex(p.x), tex(p.z), true), 1.12)
                } else if n.z > 0.5 {
                    (block.texel(tex(p.x), tex(1.0 - p.y), false), 0.86)
                } else {
                    (block.texel(tex(1.0 - p.z), tex(1.0 - p.y), false), 0.64)
                }
            });
            if let Some((c, k)) = c {
                px[y * ICON + x] = [c[0] * k, c[1] * k, c[2] * k, 1.0];
            }
        }
    }
    let base = px.clone();
    for y in 0..ICON as i32 {
        for x in 0..ICON as i32 {
            let i = y as usize * ICON + x as usize;
            if base[i][3] > 0.0 {
                continue;
            }
            let near = [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().find_map(|(dx, dy)| {
                let (nx, ny) = (x + dx, y + dy);
                let ok = (0..ICON as i32).contains(&nx) && (0..ICON as i32).contains(&ny);
                ok.then(|| base[ny as usize * ICON + nx as usize]).filter(|c| c[3] > 0.0)
            });
            if let Some(c) = near {
                px[i] = [c[0] * 0.26 + 0.04, c[1] * 0.26 + 0.035, c[2] * 0.26 + 0.075, 1.0];
            }
        }
    }
    let data = px.iter().flat_map(|c| c.map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8)).collect();
    let mut img = Image::new(
        Extent3d { width: ICON as u32, height: ICON as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::nearest();
    img
}

/// Блок, который ставит предмет.
pub fn of(item: Item) -> Option<Block> {
    match item {
        Item::Block(b) => Some(b),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Лист новых иконок ×4 для осмотра: `cargo test block_icon_sheet -- --ignored` → `shots/block_icons.png`.
    #[test]
    #[ignore]
    fn block_icon_sheet() {
        let list = &Block::ALL[63..];
        let (cols, k) = (9usize, 4usize);
        let (w, h) = (cols * (ICON + 2) * k, list.len().div_ceil(cols) * (ICON + 2) * k);
        let mut px = vec![70u8; w * h * 4];
        for (n, b) in list.iter().enumerate() {
            let data = icon(*b).data.unwrap();
            for y in 0..ICON * k {
                for x in 0..ICON * k {
                    let s = (y / k * ICON + x / k) * 4;
                    if data[s + 3] > 0 {
                        let d = ((n / cols * (ICON + 2) * k + y) * w + n % cols * (ICON + 2) * k + x) * 4;
                        px[d..d + 4].copy_from_slice(&data[s..s + 4]);
                    }
                }
            }
        }
        px.chunks_mut(4).for_each(|p| p[3] = 255);
        let img = Image::new(Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 }, TextureDimension::D2, px, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
        img.try_into_dynamic().unwrap().save("shots/block_icons.png").unwrap();
    }

    #[test]
    fn ids_are_unique_and_icons_visible() {
        for b in Block::ALL {
            assert_eq!(Block::from_id(b.id()), Some(b));
            assert_eq!(Item::from_id(b.id()), Some(Item::Block(b)));
            let n = icon(b).data.unwrap().chunks(4).filter(|p| p[3] > 0).count();
            assert!(n > 110, "{b:?}: {n}");
            assert!(b.base() == Block::Glass || b.modeled() || materials().iter().any(|m| m.0 == b.material(0).0));
        }
    }

    #[test]
    fn poses_follow_the_hit_point_and_the_look() {
        let mid = Vec3::splat(0.4);
        let log = |n| Block::PalmLog.pose(n, mid, Vec3::X, 0).1;
        assert_eq!((log(Vec3::Y), log(Vec3::NEG_X), log(Vec3::Z)), (1, 0, 2));
        assert_eq!(Block::PalmLog.pose(Vec3::Z, mid, Vec3::X, 1).1, 0);
        assert!(!Block::Stone.turns() && Block::BrickStairs.turns());
        let slab = |y| Block::StoneSlab.pose(Vec3::X, Vec3::new(0.0, y, 0.5), Vec3::X, 0).0;
        assert_eq!((slab(0.2), slab(0.7)), (shapes::SLAB_LOW, shapes::SLAB_HIGH));
        for q in 0..4u8 {
            let at = Vec3::new(0.2 + 0.6 * (q & 1) as f32, 0.0, 0.2 + 0.6 * (q >> 1) as f32);
            assert_eq!(Block::PlankPillar.pose(Vec3::Y, at, Vec3::X, 0).0, shapes::pillar(q));
        }
        // Высокая сторона там, куда смотрит игрок; четыре поворота V возвращают назад.
        for (k, f) in [Vec3::NEG_Z, Vec3::NEG_X, Vec3::Z, Vec3::X].into_iter().enumerate() {
            let st = |n, y, turns| Block::StoneStairs.pose(n, Vec3::new(0.5, y, 0.5), f, turns).0;
            assert_eq!(st(Vec3::Y, 0.9, 0), shapes::stairs(k as u8, false));
            assert_eq!(st(Vec3::NEG_Y, 0.1, 0), shapes::stairs(k as u8, true));
            assert_eq!(st(Vec3::X, 0.8, 0), shapes::stairs(k as u8, true));
            assert_eq!(st(Vec3::Y, 0.0, 1), shapes::stairs(k as u8 + 1, false));
            let high = shapes::boxes(st(Vec3::Y, 0.0, 0)).into_iter().find(|b| b.0.y == 0.5).unwrap();
            assert!(((high.0 + high.1) * 0.5 - 0.5).dot(f) > 0.2);
        }
    }
}
