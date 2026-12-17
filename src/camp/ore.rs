//! Минералы шахты: уголь, железо, лазурит, золото, серебро, свинец, пирит, рубин, изумруд.
//! Пирит, рубин, серебро и изумруд сделаны по рисункам пользователя (docs/refs/crystal-*.png,
//! модели в `camp/gems.rs`), у них есть цена в долларах, зависящая от размера кристалла.
//! Ещё 12 минералов по docs/archive/MINERALS.md и 28 кристаллов витрины: пока только предметы (в мире их ещё нет).
//! Новый минерал = новая строка в `Mineral`, `ALL` и таблицах ниже.

/// Минерал из рудоносного камня.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Mineral {
    Coal,
    Iron,
    Lapis,
    Gold,
    Silver,
    Lead,
    Pyrite,
    Ruby,
    Emerald,
    Tanzanite,
    // 12 минералов из docs/archive/MINERALS.md. Новые — только в конец: номер варианта входит в зерно моделей.
    Galena,
    DesertRose,
    Aragonite,
    OpticalCalcite,
    Vanadinite,
    Moldavite,
    Charoite,
    Torbernite,
    Scheelite,
    WatermelonTourmaline,
    Benitoite,
    Painite,
    // Кристаллы витрины (crystals.ron): по просьбе пользователя 2026-11-25 тоже предметы.
    Amethyst,
    Aquamarine,
    Peridot,
    RoseQuartz,
    Topaz,
    Ametrine,
    Opal,
    Bismuth,
    Labradorite,
    BlackOpal,
    Alexandrite,
    Fluorite,
    Malachite,
    TigersEye,
    Crocoite,
    Stibnite,
    Azurmalachite,
    Cinnabar,
    Rhodochrosite,
    Kyanite,
    Orpiment,
    Realgar,
    Dioptase,
    Celestite,
    Uvarovite,
    Kunzite,
    Spodumene,
    RainbowObsidian,
    /// Янтарь из травы Янтарного Леса и сера Серных Пещер (docs/archive/AMBER_SULFUR.md).
    Amber,
    Sulfur,
}

impl Mineral {
    pub const ALL: [Mineral; 52] = [
        Mineral::Coal,
        Mineral::Iron,
        Mineral::Lapis,
        Mineral::Gold,
        Mineral::Silver,
        Mineral::Lead,
        Mineral::Pyrite,
        Mineral::Ruby,
        Mineral::Emerald,
        Mineral::Tanzanite,
        Mineral::Galena,
        Mineral::DesertRose,
        Mineral::Aragonite,
        Mineral::OpticalCalcite,
        Mineral::Vanadinite,
        Mineral::Moldavite,
        Mineral::Charoite,
        Mineral::Torbernite,
        Mineral::Scheelite,
        Mineral::WatermelonTourmaline,
        Mineral::Benitoite,
        Mineral::Painite,
        Mineral::Amethyst,
        Mineral::Aquamarine,
        Mineral::Peridot,
        Mineral::RoseQuartz,
        Mineral::Topaz,
        Mineral::Ametrine,
        Mineral::Opal,
        Mineral::Bismuth,
        Mineral::Labradorite,
        Mineral::BlackOpal,
        Mineral::Alexandrite,
        Mineral::Fluorite,
        Mineral::Malachite,
        Mineral::TigersEye,
        Mineral::Crocoite,
        Mineral::Stibnite,
        Mineral::Azurmalachite,
        Mineral::Cinnabar,
        Mineral::Rhodochrosite,
        Mineral::Kyanite,
        Mineral::Orpiment,
        Mineral::Realgar,
        Mineral::Dioptase,
        Mineral::Celestite,
        Mineral::Uvarovite,
        Mineral::Kunzite,
        Mineral::Spodumene,
        Mineral::RainbowObsidian,
        Mineral::Amber,
        Mineral::Sulfur,
    ];

    /// Кто попадается в прежней рулетке шахты (`pick_at`). Новых сюда не добавлять: изменятся готовые шахты.
    pub const MINE: [Mineral; 10] = [
        Mineral::Coal,
        Mineral::Iron,
        Mineral::Lapis,
        Mineral::Gold,
        Mineral::Silver,
        Mineral::Lead,
        Mineral::Pyrite,
        Mineral::Ruby,
        Mineral::Emerald,
        Mineral::Tanzanite,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Mineral::Coal => "Каменный уголь",
            Mineral::Iron => "Железная руда",
            Mineral::Lapis => "Лазурит",
            Mineral::Gold => "Золотая руда",
            Mineral::Silver => "Серебро",
            Mineral::Lead => "Свинцовая руда",
            Mineral::Pyrite => "Пирит",
            Mineral::Ruby => "Рубин",
            Mineral::Emerald => "Изумруд",
            Mineral::Tanzanite => "Танзанит",
            Mineral::Galena => "Галенит",
            Mineral::DesertRose => "Роза пустыни",
            Mineral::Aragonite => "Арагонит",
            Mineral::OpticalCalcite => "Исландский шпат",
            Mineral::Vanadinite => "Ванадинит",
            Mineral::Moldavite => "Молдавит",
            Mineral::Charoite => "Чароит",
            Mineral::Torbernite => "Торбернит",
            Mineral::Scheelite => "Шеелит",
            Mineral::WatermelonTourmaline => "Арбузный турмалин",
            Mineral::Benitoite => "Бенитоит",
            Mineral::Painite => "Пейнит",
            Mineral::Amethyst => "Аметист",
            Mineral::Aquamarine => "Аквамарин",
            Mineral::Peridot => "Перидот",
            Mineral::RoseQuartz => "Розовый кварц",
            Mineral::Topaz => "Топаз",
            Mineral::Ametrine => "Аметрин",
            Mineral::Opal => "Опал",
            Mineral::Bismuth => "Висмут",
            Mineral::Labradorite => "Лабрадорит",
            Mineral::BlackOpal => "Чёрный опал",
            Mineral::Alexandrite => "Александрит",
            Mineral::Fluorite => "Флюорит",
            Mineral::Malachite => "Малахит",
            Mineral::TigersEye => "Тигровый глаз",
            Mineral::Crocoite => "Крокоит",
            Mineral::Stibnite => "Антимонит",
            Mineral::Azurmalachite => "Азурмалахит",
            Mineral::Cinnabar => "Киноварь",
            Mineral::Rhodochrosite => "Родохрозит",
            Mineral::Kyanite => "Кианит",
            Mineral::Orpiment => "Аурипигмент",
            Mineral::Realgar => "Реальгар",
            Mineral::Dioptase => "Диоптаз",
            Mineral::Celestite => "Целестин",
            Mineral::Uvarovite => "Уваровит",
            Mineral::Kunzite => "Кунцит",
            Mineral::Spodumene => "Сподумен",
            Mineral::RainbowObsidian => "Радужный обсидиан",
            Mineral::Amber => "Янтарь",
            Mineral::Sulfur => "Самородная сера",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Mineral::Coal => "coal",
            Mineral::Iron => "ironore",
            Mineral::Lapis => "lapis",
            Mineral::Gold => "goldore",
            Mineral::Silver => "silverore",
            Mineral::Lead => "leadore",
            Mineral::Pyrite => "pyrite",
            Mineral::Ruby => "ruby",
            Mineral::Emerald => "emerald",
            Mineral::Tanzanite => "tanzanite",
            Mineral::Galena => "galena",
            Mineral::DesertRose => "desert_rose",
            Mineral::Aragonite => "aragonite",
            Mineral::OpticalCalcite => "optical_calcite",
            Mineral::Vanadinite => "vanadinite",
            Mineral::Moldavite => "moldavite",
            Mineral::Charoite => "charoite",
            Mineral::Torbernite => "torbernite",
            Mineral::Scheelite => "scheelite",
            Mineral::WatermelonTourmaline => "watermelon_tourmaline",
            Mineral::Benitoite => "benitoite",
            Mineral::Painite => "painite",
            Mineral::Amethyst => "amethyst",
            Mineral::Aquamarine => "aquamarine",
            Mineral::Peridot => "peridot",
            Mineral::RoseQuartz => "rose_quartz",
            Mineral::Topaz => "topaz",
            Mineral::Ametrine => "ametrine",
            Mineral::Opal => "opal",
            Mineral::Bismuth => "bismuth",
            Mineral::Labradorite => "labradorite",
            Mineral::BlackOpal => "black_opal",
            Mineral::Alexandrite => "alexandrite",
            Mineral::Fluorite => "fluorite",
            Mineral::Malachite => "malachite",
            Mineral::TigersEye => "tigers_eye",
            Mineral::Crocoite => "crocoite",
            Mineral::Stibnite => "stibnite",
            Mineral::Azurmalachite => "azurmalachite",
            Mineral::Cinnabar => "cinnabar",
            Mineral::Rhodochrosite => "rhodochrosite",
            Mineral::Kyanite => "kyanite",
            Mineral::Orpiment => "orpiment",
            Mineral::Realgar => "realgar",
            Mineral::Dioptase => "dioptase",
            Mineral::Celestite => "celestite",
            Mineral::Uvarovite => "uvarovite",
            Mineral::Kunzite => "kunzite",
            Mineral::Spodumene => "spodumene",
            Mineral::RainbowObsidian => "rainbow_obsidian",
            Mineral::Amber => "amber",
            Mineral::Sulfur => "sulfur",
        }
    }

    /// Цвет самого минерала (вкрапления в камне, самородок).
    pub fn color(self) -> [f32; 3] {
        match self {
            Mineral::Coal => [0.16, 0.15, 0.17],
            Mineral::Iron => [0.78, 0.42, 0.26],
            Mineral::Lapis => [0.16, 0.30, 0.86],
            Mineral::Gold => [1.00, 0.80, 0.22],
            Mineral::Silver => [0.70, 0.80, 0.92],
            Mineral::Lead => [0.46, 0.50, 0.62],
            Mineral::Pyrite => [0.96, 0.78, 0.10],
            Mineral::Ruby => [0.93, 0.13, 0.17],
            Mineral::Emerald => [0.16, 0.70, 0.30],
            Mineral::Tanzanite => [0.55, 0.10, 0.82],
            Mineral::Galena => [0.52, 0.56, 0.62],
            Mineral::DesertRose => [0.86, 0.76, 0.60],
            Mineral::Aragonite => [0.94, 0.72, 0.64],
            Mineral::OpticalCalcite => [0.76, 0.87, 0.96],
            Mineral::Vanadinite => [0.88, 0.26, 0.10],
            Mineral::Moldavite => [0.34, 0.52, 0.18],
            Mineral::Charoite => [0.56, 0.32, 0.76],
            Mineral::Torbernite => [0.30, 0.80, 0.22],
            Mineral::Scheelite => [0.92, 0.58, 0.16],
            Mineral::WatermelonTourmaline => [0.94, 0.36, 0.54],
            Mineral::Benitoite => [0.14, 0.30, 0.86],
            Mineral::Painite => [0.40, 0.12, 0.10],
            Mineral::Amethyst => [0.82, 0.74, 0.95],
            Mineral::Aquamarine => [0.58, 0.84, 0.87],
            Mineral::Peridot => [0.67, 0.88, 0.57],
            Mineral::RoseQuartz => [0.94, 0.89, 0.90],
            Mineral::Topaz => [0.94, 0.63, 0.25],
            Mineral::Ametrine => [0.78, 0.60, 0.91],
            Mineral::Opal => [0.80, 0.84, 0.92],
            Mineral::Bismuth => [0.72, 0.75, 0.79],
            Mineral::Labradorite => [0.25, 0.50, 0.85],
            Mineral::BlackOpal => [0.18, 0.72, 0.85],
            Mineral::Alexandrite => [0.21, 0.75, 0.63],
            Mineral::Fluorite => [0.66, 0.60, 0.88],
            Mineral::Malachite => [0.17, 0.72, 0.41],
            Mineral::TigersEye => [0.72, 0.51, 0.17],
            Mineral::Crocoite => [1.00, 0.42, 0.10],
            Mineral::Stibnite => [0.54, 0.56, 0.61],
            Mineral::Azurmalachite => [0.18, 0.23, 0.88],
            Mineral::Cinnabar => [0.72, 0.10, 0.15],
            Mineral::Rhodochrosite => [0.94, 0.48, 0.60],
            Mineral::Kyanite => [0.23, 0.42, 0.88],
            Mineral::Orpiment => [1.00, 0.82, 0.13],
            Mineral::Realgar => [0.88, 0.19, 0.11],
            Mineral::Dioptase => [0.00, 0.63, 0.54],
            Mineral::Celestite => [0.71, 0.83, 0.94],
            Mineral::Uvarovite => [0.12, 0.63, 0.29],
            Mineral::Kunzite => [0.91, 0.78, 0.94],
            Mineral::Spodumene => [0.85, 0.88, 0.50],
            Mineral::RainbowObsidian => [0.54, 0.23, 0.75],
            Mineral::Amber => [0.93, 0.55, 0.12],
            Mineral::Sulfur => [0.90, 0.86, 0.20],
        }
    }

    /// Цвет свечения и ауры (у угля тёплый отблеск, иначе его не видно в темноте).
    pub fn glow(self) -> [f32; 3] {
        match self {
            Mineral::Coal => [0.55, 0.55, 0.62],
            Mineral::Iron => [1.00, 0.62, 0.40],
            Mineral::Lapis => [0.35, 0.55, 1.00],
            Mineral::Gold => [1.00, 0.85, 0.30],
            Mineral::Silver => [0.80, 0.92, 1.00],
            Mineral::Lead => [0.62, 0.66, 0.90],
            Mineral::Pyrite => [1.00, 0.82, 0.30],
            Mineral::Ruby => [1.00, 0.35, 0.38],
            Mineral::Emerald => [0.40, 1.00, 0.55],
            Mineral::Tanzanite => [0.78, 0.45, 1.00],
            Mineral::Galena => [0.82, 0.88, 1.00],
            Mineral::DesertRose => [1.00, 0.92, 0.76],
            Mineral::Aragonite => [1.00, 0.82, 0.74],
            Mineral::OpticalCalcite => [0.86, 0.95, 1.00],
            Mineral::Vanadinite => [1.00, 0.50, 0.25],
            Mineral::Moldavite => [0.62, 0.90, 0.36],
            Mineral::Charoite => [0.82, 0.62, 1.00],
            Mineral::Torbernite => [0.52, 1.00, 0.36],
            Mineral::Scheelite => [1.00, 0.76, 0.36],
            Mineral::WatermelonTourmaline => [1.00, 0.60, 0.74],
            Mineral::Benitoite => [0.28, 0.80, 1.00],
            Mineral::Painite => [0.86, 0.36, 0.28],
            Mineral::Amethyst => [0.98, 0.91, 1.00],
            Mineral::Aquamarine => [0.94, 1.00, 0.98],
            Mineral::Peridot => [0.90, 1.00, 0.83],
            Mineral::RoseQuartz => [1.00, 0.98, 0.98],
            Mineral::Topaz => [1.00, 0.88, 0.66],
            Mineral::Ametrine => [0.96, 0.89, 1.00],
            Mineral::Opal => [0.99, 1.00, 1.00],
            Mineral::Bismuth => [0.97, 0.98, 1.00],
            Mineral::Labradorite => [0.56, 0.82, 1.00],
            Mineral::BlackOpal => [1.00, 0.32, 0.72],
            Mineral::Alexandrite => [0.75, 1.00, 0.93],
            Mineral::Fluorite => [0.93, 0.91, 1.00],
            Mineral::Malachite => [0.54, 1.00, 0.75],
            Mineral::TigersEye => [1.00, 0.83, 0.45],
            Mineral::Crocoite => [1.00, 0.69, 0.44],
            Mineral::Stibnite => [0.94, 0.96, 1.00],
            Mineral::Azurmalachite => [0.54, 0.60, 1.00],
            Mineral::Cinnabar => [1.00, 0.40, 0.47],
            Mineral::Rhodochrosite => [1.00, 0.78, 0.85],
            Mineral::Kyanite => [0.62, 0.75, 1.00],
            Mineral::Orpiment => [1.00, 0.96, 0.63],
            Mineral::Realgar => [1.00, 0.54, 0.44],
            Mineral::Dioptase => [0.50, 1.00, 0.88],
            Mineral::Celestite => [0.93, 0.97, 1.00],
            Mineral::Uvarovite => [0.53, 1.00, 0.59],
            Mineral::Kunzite => [1.00, 0.96, 1.00],
            Mineral::Spodumene => [0.97, 1.00, 0.82],
            Mineral::RainbowObsidian => [1.00, 0.89, 0.30],
            Mineral::Amber => [1.00, 0.72, 0.30],
            Mineral::Sulfur => [0.96, 1.00, 0.45],
        }
    }

    /// Редкость 1..=5 для карточки: 3 — редкая (голубая), 4 — эпическая (фиолетовая), 5 — легендарная.
    pub fn rarity(self) -> u8 {
        match self {
            Mineral::Coal => 1,
            Mineral::Iron | Mineral::Lead => 2,
            Mineral::Silver | Mineral::Lapis | Mineral::Ruby => 3,
            Mineral::Gold | Mineral::Pyrite | Mineral::Emerald | Mineral::Tanzanite => 4,
            Mineral::Galena | Mineral::DesertRose | Mineral::Aragonite
            | Mineral::RoseQuartz
            | Mineral::Fluorite
            | Mineral::TigersEye => 1,
            Mineral::OpticalCalcite | Mineral::Vanadinite | Mineral::Moldavite
            | Mineral::Amethyst
            | Mineral::Peridot
            | Mineral::Labradorite
            | Mineral::Malachite
            | Mineral::Stibnite
            | Mineral::Azurmalachite
            | Mineral::Cinnabar
            | Mineral::Kyanite
            | Mineral::Orpiment
            | Mineral::Realgar
            | Mineral::Celestite
            | Mineral::Spodumene => 2,
            Mineral::Charoite | Mineral::Torbernite | Mineral::Scheelite
            | Mineral::Aquamarine
            | Mineral::Topaz
            | Mineral::Ametrine
            | Mineral::Bismuth
            | Mineral::Crocoite
            | Mineral::Rhodochrosite
            | Mineral::Dioptase
            | Mineral::Uvarovite
            | Mineral::Kunzite
            | Mineral::RainbowObsidian => 3,
            Mineral::Amber | Mineral::Sulfur => 2,
            Mineral::WatermelonTourmaline | Mineral::Benitoite
            | Mineral::Opal => 4,
            Mineral::Painite
            | Mineral::BlackOpal
            | Mineral::Alexandrite => 5,
        }
    }

    /// Цена в долларах: от самого мелкого кристалла до самого крупного (`None` — пока без цены).
    pub fn price_range(self) -> Option<(u32, u32)> {
        match self {
            Mineral::Pyrite => Some((500, 600)),
            Mineral::Ruby => Some((250, 300)),
            Mineral::Silver => Some((230, 290)),
            Mineral::Emerald => Some((450, 570)),
            Mineral::Coal => Some((40, 60)),
            Mineral::Iron => Some((90, 120)),
            Mineral::Lead => Some((120, 160)),
            Mineral::Lapis => Some((200, 260)),
            Mineral::Tanzanite => Some((420, 530)),
            Mineral::Gold => Some((600, 750)),
            Mineral::Galena => Some((8, 12)),
            Mineral::DesertRose => Some((10, 15)),
            Mineral::Aragonite => Some((12, 18)),
            Mineral::OpticalCalcite => Some((40, 50)),
            Mineral::Vanadinite => Some((50, 70)),
            Mineral::Moldavite => Some((75, 95)),
            Mineral::Charoite => Some((155, 185)),
            Mineral::Torbernite => Some((190, 230)),
            Mineral::Scheelite => Some((235, 285)),
            Mineral::WatermelonTourmaline => Some((400, 460)),
            Mineral::Benitoite => Some((560, 600)),
            Mineral::Painite => Some((1600, 2000)),
            Mineral::Amethyst => Some((60, 85)),
            Mineral::Aquamarine => Some((170, 220)),
            Mineral::Peridot => Some((70, 100)),
            Mineral::RoseQuartz => Some((12, 20)),
            Mineral::Topaz => Some((160, 210)),
            Mineral::Ametrine => Some((180, 230)),
            Mineral::Opal => Some((400, 480)),
            Mineral::Bismuth => Some((150, 190)),
            Mineral::Labradorite => Some((80, 110)),
            Mineral::BlackOpal => Some((1300, 1700)),
            Mineral::Alexandrite => Some((1500, 1900)),
            Mineral::Fluorite => Some((14, 24)),
            Mineral::Malachite => Some((50, 75)),
            Mineral::TigersEye => Some((15, 25)),
            Mineral::Crocoite => Some((190, 240)),
            Mineral::Stibnite => Some((45, 65)),
            Mineral::Azurmalachite => Some((65, 90)),
            Mineral::Cinnabar => Some((60, 85)),
            Mineral::Rhodochrosite => Some((160, 210)),
            Mineral::Kyanite => Some((55, 80)),
            Mineral::Orpiment => Some((45, 70)),
            Mineral::Realgar => Some((50, 75)),
            Mineral::Dioptase => Some((200, 260)),
            Mineral::Celestite => Some((40, 60)),
            Mineral::Uvarovite => Some((220, 280)),
            Mineral::Kunzite => Some((200, 250)),
            Mineral::Spodumene => Some((40, 60)),
            Mineral::RainbowObsidian => Some((150, 200)),
            Mineral::Amber => Some((45, 105)),
            Mineral::Sulfur => Some((40, 60)),
        }
    }

    /// Цена кристалла размера `size` 0..1 (0 — самый мелкий), округлена до доллара.
    pub fn price(self, size: f32) -> Option<u32> {
        self.price_range().map(|(lo, hi)| lo + ((hi - lo) as f32 * size.clamp(0.0, 1.0)).round() as u32)
    }

    /// Как часто попадается камень с этим минералом (доли, сумма любая).
    pub fn weight(self) -> f32 {
        match self {
            Mineral::Coal => 34.0,
            Mineral::Iron => 24.0,
            Mineral::Lead => 16.0,
            Mineral::Silver => 10.0,
            Mineral::Lapis => 10.0,
            Mineral::Gold => 6.0,
            Mineral::Pyrite => 8.0,
            Mineral::Ruby => 7.0,
            Mineral::Emerald => 5.0,
            Mineral::Tanzanite => 5.0,
            // Не в рулетке (`MINE`): места новых минералов — отдельный список.
            _ => 0.0,
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Mineral::Coal => "Чёрный блестящий камень из шахты. Горит жарче древесины.",
            Mineral::Iron => "Рыжеватая руда. Из неё выйдет железо для инструментов.",
            Mineral::Lapis => "Синие столбики кристаллов на светлой плите породы. Ценится в науке.",
            Mineral::Gold => "Редкая жёлтая руда. Мягкая и очень ценная.",
            Mineral::Silver => "Самородок серебра с тёмными прожилками и холодным блеском.",
            Mineral::Lead => "Тяжёлая сизая руда. Защищает от излучения.",
            Mineral::Pyrite => "«Золото дураков»: золотые столбики кристаллов, растущие прямо из камня.",
            Mineral::Ruby => "Алые кристаллы на тёмно-бордовой породе.",
            Mineral::Emerald => "Зелёный кристалл-ромб, внутри светится жёлто-зелёным.",
            Mineral::Tanzanite => "Толстые фиолетовые столбы с белыми гранями.",
            // TODO(lore): короткие настоящие факты, потом заменить текстами по сюжету.
            Mineral::Galena => "Кубики с зеркальным блеском, тяжёлые, как металл. Главная руда свинца.",
            Mineral::DesertRose => "Гипс с песком, сросшийся лепестками. Растёт в сухих песках, где испаряется вода.",
            Mineral::Aragonite => "Пучок тонких игл. Из этого же минерала состоят жемчуг и перламутр.",
            Mineral::OpticalCalcite => "Прозрачный кальцит. Если смотреть сквозь него, всё двоится.",
            Mineral::Vanadinite => "Огненно-красные шестигранные бочонки. Из такой руды получают ванадий.",
            Mineral::Moldavite => "Природное стекло. Застыло из брызг, когда 15 миллионов лет назад упал метеорит.",
            Mineral::Charoite => "Сиреневый камень с шёлковыми завитками. Его нашли только в Сибири, у реки Чары.",
            Mineral::Torbernite => "Зелёные квадратные пластинки с медью и ураном. Радиоактивен.",
            Mineral::Scheelite => "Медовые двойные пирамидки. Руда вольфрама, самого тугоплавкого металла.",
            Mineral::WatermelonTourmaline => "Розовый внутри и зелёный снаружи: цвет сменился, пока кристалл рос.",
            Mineral::Benitoite => "Синие треугольные кристаллы. Камни для огранки находили лишь в Калифорнии.",
            Mineral::Painite => "Один из самых редких минералов: долгое время в мире знали всего два кристалла.",
            Mineral::Amethyst => "Фиолетовый кварц. Цвет ему дало железо и слабое природное излучение.",
            Mineral::Aquamarine => "Голубой берилл, родственник изумруда. Название значит «морская вода».",
            Mineral::Peridot => "Оливково-зелёный. Его находят в застывшей лаве и даже в метеоритах.",
            Mineral::RoseQuartz => "Нежно-розовый кварц. Встречается глыбами, а ровные кристаллы очень редки.",
            Mineral::Topaz => "Очень твёрдый: царапает кварц. Бывает медовым, голубым и бесцветным.",
            Mineral::Ametrine => "Аметист и цитрин в одном кристалле. Почти весь добывают в Боливии.",
            Mineral::Opal => "Внутри крошечные шарики кремнезёма: на них свет распадается на цвета.",
            Mineral::Bismuth => "Металл с радужной плёнкой и ступеньками. Такие кристаллы чаще выращивают люди.",
            Mineral::Labradorite => "Тёмный камень с синими вспышками. Назван в честь полуострова Лабрадор.",
            Mineral::BlackOpal => "Тёмный опал с яркими вспышками. Самые известные находят в Австралии.",
            Mineral::Alexandrite => "Днём зелёный, при свече красный. Впервые найден на Урале.",
            Mineral::Fluorite => "Растёт кубиками и светится под ультрафиолетом. В честь него назвали флуоресценцию.",
            Mineral::Malachite => "Зелёный камень с полосами, в нём много меди. Раньше из него делали краску.",
            Mineral::TigersEye => "Кварц с волокнами внутри: блик бежит по нему, как зрачок.",
            Mineral::Crocoite => "Оранжевые иглы. В этом минерале впервые открыли хром.",
            Mineral::Stibnite => "Стальные мечи кристаллов. Главная руда сурьмы.",
            Mineral::Azurmalachite => "Синий азурит и зелёный малахит, сросшиеся вместе.",
            Mineral::Cinnabar => "Алая руда ртути. Ядовита, хотя раньше была дорогой краской.",
            Mineral::Rhodochrosite => "Малиновый минерал марганца. В срезе похож на розу.",
            Mineral::Kyanite => "Синие лезвия. Вдоль кристалла он мягче, чем поперёк.",
            Mineral::Orpiment => "Золотисто-жёлтый и ядовитый: внутри мышьяк.",
            Mineral::Realgar => "Красная руда мышьяка. На свету медленно рассыпается в жёлтый порошок.",
            Mineral::Dioptase => "Изумрудно-зелёный минерал меди. Его долго путали с изумрудом.",
            Mineral::Celestite => "Небесно-голубая жеода. Из этого минерала получают стронций для красных салютов.",
            Mineral::Uvarovite => "Самый редкий из обычных гранатов, всегда зелёный. Открыт на Урале.",
            Mineral::Kunzite => "Розово-сиреневый сподумен. Если долго держать на солнце, бледнеет.",
            Mineral::Spodumene => "Руда лития, того самого из батареек. Кристаллы бывают длиной больше десяти метров.",
            Mineral::RainbowObsidian => "Вулканическое стекло. Радугу дают тончайшие слои крошечных кристалликов.",
            Mineral::Amber => "Застывшая смола древних деревьев. Попадается в траве Янтарного Леса, маленькими и большими камушками.",
            Mineral::Sulfur => "Жёлтые хрупкие кристаллы из Серных Пещер. Пахнет тухлыми яйцами и легко горит.",
        }
    }

    /// Во сколько раз чаще (реже) минерал на этаже шахты (0 — верхний). Ноль — на этом этаже его нет:
    /// редкие (серебро, лазурит, рубин) со 2-го этажа, эпические (золото, пирит, изумруд, танзанит)
    /// с 4-го. Рудные камни на суше берут этаж 0.
    fn depth(self, floor: usize) -> f32 {
        const ROWS: [[f32; 4]; 7] = [
            // уголь, железо и свинец, редкие, эпические
            [1.00, 0.60, 0.0, 0.0],
            [0.80, 1.00, 0.35, 0.0],
            [0.60, 1.00, 1.00, 0.0],
            [0.45, 0.80, 1.40, 0.60],
            [0.35, 0.60, 1.40, 1.40],
            [0.30, 0.50, 1.40, 2.20],
            [0.30, 0.50, 1.40, 2.80],
        ];
        ROWS[floor.min(ROWS.len() - 1)][(self.rarity() as usize - 1).min(3)]
    }

    /// Редкие минералы шахты (Update 6.1): этаж (0 — верхний) и минерал каждого выступа. Не рулетка, а список:
    /// в каждом мире есть всё, что нужно Облучателю и высшим инструментам. Место в списке — номер
    /// выступа в сохранении (`underground::EXTRA_BASE`), поэтому новое — только в конец.
    /// Ванадинит и арбузный турмалин ждут своих биомов.
    pub fn extra_plan() -> Vec<(usize, Mineral)> {
        use Mineral::*;
        let mut out = Vec::new();
        // Обычные: этажи 2–4, по пять на мир.
        for m in [Galena, RoseQuartz, Fluorite, TigersEye] {
            out.extend([1, 1, 2, 2, 3].map(|f| (f, m)));
        }
        // Необычные: этажи 2–5, по одному на этаж.
        for m in [Moldavite, Amethyst, Labradorite, Malachite, Stibnite, Azurmalachite, Cinnabar, Kyanite, Orpiment, Realgar, Spodumene] {
            out.extend([1, 2, 3, 4].map(|f| (f, m)));
        }
        // Редкие: этажи 4–7, по два на мир (через этаж).
        let rare = [Charoite, Torbernite, Scheelite, Aquamarine, Topaz, Ametrine, Bismuth, Crocoite, Rhodochrosite, Dioptase, Uvarovite, Kunzite, RainbowObsidian];
        for (i, m) in rare.into_iter().enumerate() {
            out.extend([3 + i % 2, 5 + i % 2].map(|f| (f, m)));
        }
        // Эпические и легендарные: два нижних этажа. Бенитоит и пейнит — лезвия высших инструментов.
        out.extend([(5, Benitoite), (5, Benitoite), (6, Benitoite), (6, Benitoite)]);
        out.extend([(5, Painite), (6, Painite), (6, Painite)]);
        for m in [Opal, BlackOpal, Alexandrite] {
            out.extend([5, 6].map(|f| (f, m)));
        }
        out
    }

    /// Минерал по случайному числу 0..1 с учётом `weight` и этажа (0 — верхний).
    pub fn pick_at(roll: f32, floor: usize) -> Mineral {
        let total: f32 = Self::MINE.iter().map(|m| m.weight() * m.depth(floor)).sum();
        let mut t = roll.clamp(0.0, 0.9999) * total;
        for m in Self::MINE {
            t -= m.weight() * m.depth(floor);
            if t < 0.0 {
                return m;
            }
        }
        Mineral::Coal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_covers_every_mineral_deep_and_coal_leads_on_top() {
        let count = |floor| {
            let mut seen = std::collections::HashMap::new();
            for i in 0..1000 {
                *seen.entry(Mineral::pick_at(i as f32 / 1000.0, floor)).or_insert(0) += 1;
            }
            seen
        };
        let deep = count(crate::camp::mine::FLOORS - 1);
        assert!(Mineral::MINE.iter().all(|m| deep.contains_key(m)));
        let top = count(0);
        assert!(top.values().all(|&n| n <= top[&Mineral::Coal]));
    }

    /// Золото и танзанит не на первых этажах: иначе финальный апгрейд за пару минут.
    #[test]
    fn rare_ores_only_deeper() {
        let max_rarity = |floor| (0..1000).map(|i| Mineral::pick_at(i as f32 / 1000.0, floor).rarity()).max().unwrap();
        assert_eq!((max_rarity(0), max_rarity(1), max_rarity(2), max_rarity(3)), (2, 3, 3, 4));
        let rare = |floor| (0..1000).filter(|i| Mineral::pick_at(*i as f32 / 1000.0, floor).rarity() == 4).count();
        assert!(rare(3) < rare(4) && rare(4) < rare(5), "{} {} {}", rare(3), rare(4), rare(5));
    }

    /// Редкие — не выше своих этажей, и каждый минерал, которого нет в других местах, в списке есть.
    #[test]
    fn extra_plan_covers_missing_minerals_by_depth() {
        let plan = Mineral::extra_plan();
        for (f, m) in &plan {
            let ok = match m.rarity() {
                1 => 1..=3,
                2 => 1..=4,
                3 => 3..=6,
                _ => 5..=6,
            };
            assert!(ok.contains(f), "{m:?} на этаже {f}");
            assert!(!Mineral::MINE.contains(m));
        }
        let mut found: std::collections::HashSet<Mineral> = plan.iter().map(|p| p.1).collect();
        found.extend(Mineral::MINE);
        found.extend([Mineral::Sulfur, Mineral::Peridot, Mineral::Amber]);
        found.extend(crate::seacave::ores::MINERALS.map(|m| m.0));
        let missing: Vec<_> = Mineral::ALL.into_iter().filter(|m| !found.contains(m)).collect();
        assert_eq!(missing, [Mineral::Vanadinite, Mineral::WatermelonTourmaline]);
        assert!(found.len() >= crate::books::Discovered::irradiator_need(), "Облучатель не открыть: {}", found.len());
        // Всё для реакций, рецептов и лезвий добывается.
        let ore = |i: crate::inventory::Item| if let crate::inventory::Item::Ore(m) = i { Some(m) } else { None };
        for r in crate::irradiator::reactions() {
            for id in [&r.a.0, &r.b.0] {
                if let Some(m) = crate::inventory::Item::from_id(id).and_then(ore) {
                    assert!(found.contains(&m), "реакция просит {m:?}");
                }
            }
        }
        for r in crate::craft::RECIPES {
            for n in r.needs {
                if let crate::craft::Need::Item(i, _) = n
                    && let Some(m) = ore(*i)
                {
                    assert!(found.contains(&m), "рецепт просит {m:?}");
                }
            }
        }
        for b in crate::inventory::mods::Material::BLADES {
            assert!(ore(b.item()).is_none_or(|m| found.contains(&m)), "лезвие просит {b:?}");
        }
    }

    #[test]
    fn price_grows_with_size() {
        assert_eq!(Mineral::Pyrite.price(0.0), Some(500));
        assert_eq!(Mineral::Pyrite.price(1.0), Some(600));
        assert_eq!(Mineral::Ruby.price(0.5), Some(275));
        assert_eq!(Mineral::Silver.price(2.0), Some(290));
        assert_eq!(Mineral::Emerald.price(0.0), Some(450));
        assert_eq!(Mineral::Coal.price(0.5), Some(50));
        assert!(Mineral::ALL.iter().all(|m| m.price(0.5).is_some()));
    }

    #[test]
    fn ids_are_unique() {
        let ids: std::collections::HashSet<_> = Mineral::ALL.iter().map(|m| m.id()).collect();
        assert_eq!(ids.len(), Mineral::ALL.len());
    }

    /// Новые минералы (docs/archive/MINERALS.md): цены в границах своей редкости, в прежнюю рулетку не попали.
    #[test]
    fn new_minerals_have_prices_in_their_bands() {
        let new: Vec<Mineral> = Mineral::ALL.into_iter().filter(|m| !Mineral::MINE.contains(m)).collect();
        assert_eq!(new.len(), 42);
        for m in new {
            let (lo, hi) = m.price_range().expect("цена");
            let band = match m.rarity() {
                1 => 8..=25,
                2 => 40..=110,
                3 => 150..=300,
                4 => 400..=600,
                _ => 1200..=2500,
            };
            assert!(lo < hi && band.contains(&lo) && band.contains(&hi), "{m:?}: {lo}-{hi}");
            assert!(m.weight() == 0.0 && !m.description().is_empty());
        }
    }

    #[test]
    fn names_are_unique() {
        let names: std::collections::HashSet<_> = Mineral::ALL.iter().map(|m| m.name()).collect();
        assert_eq!(names.len(), Mineral::ALL.len());
    }
}
