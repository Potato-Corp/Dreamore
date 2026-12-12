//! Виды рыб: редкость, вес, назначение, окраска, где и когда клюют.
//! Новая рыба = новая строка в `Species`, `Species::ALL` и в `info`.

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Species {
    Sardine,
    Mackerel,
    Clownfish,
    Puffer,
    Angelfish,
    Snapper,
    Tuna,
    Swordfish,
    Ray,
    Moonfish,
    Glassfish,
    DreamEel,
    GoldenCarp,
    // 2026-11-25: ещё рыбы и морские животные. Новые — в конец.
    Anchovy,
    Herring,
    Cod,
    Flounder,
    SeaBass,
    BlueTang,
    Parrotfish,
    Salmon,
    Triggerfish,
    Lionfish,
    Barracuda,
    Dorado,
    Moray,
    Grouper,
    Seahorse,
    Coelacanth,
    Urchin,
    Starfish,
    Shrimp,
    Amphipod,
    Mussel,
    Scallop,
    Crab,
    BlueCrab,
    HermitCrab,
    Crayfish,
    Lobster,
    MantisShrimp,
    SeaCucumber,
    Octopus,
    Squid,
    Jellyfish,
    Nautilus,
    // 2026-12-04: свои рыбы Янтарного Леса.
    AmberCarp,
    AmberCrab,
}

/// Где водится: категории бестиария рыб.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Home {
    /// Море вокруг Пальмового острова.
    Sea,
    /// Пруды и речки Янтарного Леса.
    Amber,
}

impl Home {
    pub const ALL: [Home; 2] = [Home::Sea, Home::Amber];

    pub fn name(self) -> &'static str {
        match self {
            Home::Sea => "Пальмовый остров",
            Home::Amber => "Янтарный Лес",
        }
    }

    /// Для сайта (`wiki_export`).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn id(self) -> &'static str {
        match self {
            Home::Sea => "palm_island",
            Home::Amber => "amber_forest",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
    Legendary,
}

/// Зачем рыба нужна: от этого чуть меняется скорость индикатора в мини-игре.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Purpose {
    Food,
    Science,
    Trophy,
}

/// Форма тела для модели и иконки.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Body {
    /// Обычная вытянутая рыба.
    Slim,
    /// Высокая плоская (рыба-ангел, карась).
    Tall,
    /// Круглая (иглобрюх).
    Round,
    /// Длинная с носом-мечом.
    Sword,
    /// Плоский скат.
    Flat,
    /// Угорь.
    Eel,
    /// Морской конёк (рыба).
    Seahorse,
    // Морские животные.
    Urchin,
    Star,
    Shrimp,
    /// Раковина: мидия, гребешок.
    Shell,
    Crab,
    /// В закрученной раковине: рак-отшельник, наутилус.
    Hermit,
    Lobster,
    Cucumber,
    Octopus,
    Squid,
    Jelly,
}

pub struct Info {
    pub name: &'static str,
    pub id: &'static str,
    pub rarity: Rarity,
    /// Вес, кг: от и до.
    pub mass: (f32, f32),
    pub purpose: Purpose,
    pub body: Body,
    /// Спина, брюхо, плавники, полосы/узор.
    pub colors: [[f32; 3]; 4],
    /// Полосы поперёк тела.
    pub stripes: bool,
    /// С какой глубины клюёт, м.
    pub depth: f32,
    /// Только ночью.
    pub night: bool,
    /// Светится (сонные рыбы).
    pub glow: bool,
    /// Длина живой рыбы, м.
    pub length: f32,
}

impl Species {
    pub const ALL: [Species; 48] = [
        Species::Sardine,
        Species::Mackerel,
        Species::Clownfish,
        Species::Puffer,
        Species::Angelfish,
        Species::Snapper,
        Species::Tuna,
        Species::Swordfish,
        Species::Ray,
        Species::Moonfish,
        Species::Glassfish,
        Species::DreamEel,
        Species::GoldenCarp,
        Species::Anchovy,
        Species::Herring,
        Species::Cod,
        Species::Flounder,
        Species::SeaBass,
        Species::BlueTang,
        Species::Parrotfish,
        Species::Salmon,
        Species::Triggerfish,
        Species::Lionfish,
        Species::Barracuda,
        Species::Dorado,
        Species::Moray,
        Species::Grouper,
        Species::Seahorse,
        Species::Coelacanth,
        Species::Urchin,
        Species::Starfish,
        Species::Shrimp,
        Species::Amphipod,
        Species::Mussel,
        Species::Scallop,
        Species::Crab,
        Species::BlueCrab,
        Species::HermitCrab,
        Species::Crayfish,
        Species::Lobster,
        Species::MantisShrimp,
        Species::SeaCucumber,
        Species::Octopus,
        Species::Squid,
        Species::Jellyfish,
        Species::Nautilus,
        Species::AmberCarp,
        Species::AmberCrab,
    ];

    pub fn info(self) -> Info {
        use Body as B;
        use Purpose as P;
        use Rarity as R;
        let i = |name, id, rarity, mass, purpose, body, colors, stripes, depth, night, glow, length| Info {
            name,
            id,
            rarity,
            mass,
            purpose,
            body,
            colors,
            stripes,
            depth,
            night,
            glow,
            length,
        };
        match self {
            Species::Sardine => i(
                "Сардина", "sardine", R::Common, (0.05, 0.2), P::Food, B::Slim,
                [[0.38, 0.52, 0.70], [0.88, 0.92, 0.96], [0.56, 0.66, 0.80], [0.25, 0.36, 0.55]],
                false, 0.0, false, false, 0.22,
            ),
            Species::Mackerel => i(
                "Скумбрия", "mackerel", R::Common, (0.3, 1.2), P::Food, B::Slim,
                [[0.20, 0.50, 0.46], [0.90, 0.92, 0.88], [0.32, 0.56, 0.52], [0.10, 0.24, 0.26]],
                true, 0.8, false, false, 0.4,
            ),
            Species::Clownfish => i(
                "Рыба-клоун", "clownfish", R::Uncommon, (0.1, 0.3), P::Trophy, B::Tall,
                [[1.0, 0.50, 0.12], [1.0, 0.66, 0.30], [0.12, 0.10, 0.10], [1.0, 1.0, 1.0]],
                true, 0.0, false, false, 0.2,
            ),
            Species::Puffer => i(
                "Иглобрюх", "puffer", R::Uncommon, (0.4, 1.5), P::Science, B::Round,
                [[0.86, 0.78, 0.40], [0.98, 0.96, 0.86], [0.70, 0.60, 0.28], [0.40, 0.32, 0.16]],
                false, 0.5, false, false, 0.35,
            ),
            Species::Angelfish => i(
                "Рыба-ангел", "angelfish", R::Uncommon, (0.2, 0.8), P::Trophy, B::Tall,
                [[0.30, 0.56, 0.98], [1.0, 0.88, 0.30], [1.0, 0.80, 0.20], [0.14, 0.24, 0.66]],
                true, 0.5, false, false, 0.3,
            ),
            Species::Snapper => i(
                "Красный луциан", "snapper", R::Common, (0.8, 4.0), P::Food, B::Slim,
                [[0.90, 0.30, 0.28], [1.0, 0.76, 0.70], [0.96, 0.44, 0.36], [0.62, 0.14, 0.14]],
                false, 1.2, false, false, 0.55,
            ),
            Species::Tuna => i(
                "Тунец", "tuna", R::Rare, (8.0, 60.0), P::Food, B::Slim,
                [[0.12, 0.20, 0.44], [0.82, 0.86, 0.92], [0.96, 0.80, 0.22], [0.08, 0.12, 0.30]],
                false, 3.0, false, false, 1.4,
            ),
            Species::Swordfish => i(
                "Рыба-меч", "swordfish", R::Rare, (20.0, 120.0), P::Trophy, B::Sword,
                [[0.26, 0.24, 0.40], [0.76, 0.78, 0.86], [0.36, 0.32, 0.52], [0.16, 0.14, 0.26]],
                false, 3.5, false, false, 1.8,
            ),
            Species::Ray => i(
                "Скат", "ray", R::Rare, (3.0, 25.0), P::Science, B::Flat,
                [[0.48, 0.42, 0.36], [0.94, 0.92, 0.88], [0.40, 0.34, 0.28], [0.28, 0.24, 0.20]],
                false, 2.0, false, false, 1.2,
            ),
            Species::Moonfish => i(
                "Лунная рыба", "moonfish", R::Epic, (2.0, 9.0), P::Science, B::Tall,
                [[0.70, 0.78, 1.0], [0.96, 0.98, 1.0], [0.84, 0.70, 1.0], [1.0, 1.0, 0.80]],
                false, 1.5, true, true, 0.6,
            ),
            Species::Glassfish => i(
                "Стеклянная рыбка", "glassfish", R::Epic, (0.05, 0.3), P::Science, B::Slim,
                [[0.70, 1.0, 0.96], [0.92, 1.0, 1.0], [0.56, 0.96, 1.0], [1.0, 0.60, 0.90]],
                false, 2.0, false, true, 0.25,
            ),
            Species::DreamEel => i(
                "Сонный угорь", "dreameel", R::Epic, (1.0, 6.0), P::Science, B::Eel,
                [[0.56, 0.32, 0.78], [0.96, 0.70, 0.96], [0.80, 0.50, 1.0], [0.36, 0.98, 0.90]],
                true, 2.5, true, true, 1.3,
            ),
            Species::AmberCarp => i(
                "Янтарный карп", "ambercarp", R::Rare, (0.8, 4.0), P::Trophy, B::Tall,
                [[0.93, 0.55, 0.12], [1.0, 0.86, 0.50], [0.98, 0.62, 0.15], [0.62, 0.30, 0.05]],
                false, 0.0, false, true, 0.55,
            ),
            Species::AmberCrab => i(
                "Янтарный краб", "ambercrab", R::Uncommon, (0.2, 0.9), P::Food, B::Crab,
                [[0.95, 0.60, 0.15], [1.0, 0.85, 0.50], [0.85, 0.45, 0.08], [0.55, 0.28, 0.05]],
                false, 0.0, false, true, 0.3,
            ),
            Species::GoldenCarp => i(
                "Золотой карась", "goldcarp", R::Legendary, (1.0, 5.0), P::Trophy, B::Tall,
                [[1.0, 0.76, 0.18], [1.0, 0.94, 0.62], [1.0, 0.56, 0.12], [0.80, 0.44, 0.06]],
                false, 1.0, false, true, 0.5,
            ),
            Species::Anchovy => i(
                "Анчоус", "anchovy", R::Common, (0.02, 0.06), P::Food, B::Slim,
                [[0.35, 0.48, 0.55], [0.90, 0.93, 0.95], [0.54, 0.64, 0.71], [0.18, 0.27, 0.35]],
                false, 0.0, false, false, 0.15,
            ),
            Species::Herring => i(
                "Сельдь", "herring", R::Common, (0.1, 0.5), P::Food, B::Slim,
                [[0.23, 0.35, 0.53], [0.87, 0.91, 0.94], [0.42, 0.53, 0.66], [0.13, 0.23, 0.36]],
                false, 0.5, false, false, 0.3,
            ),
            Species::Cod => i(
                "Треска", "cod", R::Common, (1.0, 8.0), P::Food, B::Slim,
                [[0.54, 0.48, 0.29], [0.93, 0.89, 0.80], [0.48, 0.42, 0.24], [0.34, 0.29, 0.15]],
                false, 1.8, false, false, 0.7,
            ),
            Species::Flounder => i(
                "Камбала", "flounder", R::Common, (0.3, 3.0), P::Food, B::Flat,
                [[0.60, 0.49, 0.31], [0.94, 0.90, 0.82], [0.50, 0.40, 0.24], [0.82, 0.54, 0.23]],
                false, 1.0, false, false, 0.4,
            ),
            Species::SeaBass => i(
                "Сибас", "seabass", R::Uncommon, (0.6, 5.0), P::Food, B::Slim,
                [[0.43, 0.49, 0.56], [0.94, 0.96, 0.96], [0.35, 0.41, 0.47], [0.23, 0.27, 0.32]],
                false, 0.8, false, false, 0.55,
            ),
            Species::BlueTang => i(
                "Рыба-хирург", "bluetang", R::Uncommon, (0.2, 0.6), P::Trophy, B::Tall,
                [[0.10, 0.29, 0.88], [0.23, 0.48, 0.94], [1.00, 0.85, 0.13], [0.04, 0.08, 0.25]],
                false, 0.6, false, false, 0.25,
            ),
            Species::Parrotfish => i(
                "Рыба-попугай", "parrotfish", R::Uncommon, (0.8, 5.0), P::Trophy, B::Tall,
                [[0.10, 0.69, 0.63], [0.94, 0.50, 0.66], [0.94, 0.63, 0.19], [0.38, 0.25, 0.75]],
                true, 0.8, false, false, 0.45,
            ),
            Species::Salmon => i(
                "Лосось", "salmon", R::Uncommon, (2.0, 12.0), P::Food, B::Slim,
                [[0.48, 0.54, 0.61], [0.94, 0.75, 0.69], [0.88, 0.48, 0.38], [0.29, 0.34, 0.39]],
                false, 1.2, false, false, 0.8,
            ),
            Species::Triggerfish => i(
                "Спинорог", "triggerfish", R::Uncommon, (0.5, 3.0), P::Trophy, B::Tall,
                [[0.16, 0.23, 0.31], [0.94, 0.94, 0.88], [0.94, 0.78, 0.19], [0.91, 0.91, 0.91]],
                false, 1.0, false, false, 0.4,
            ),
            Species::Lionfish => i(
                "Крылатка", "lionfish", R::Rare, (0.3, 1.2), P::Science, B::Round,
                [[0.63, 0.16, 0.09], [0.96, 0.88, 0.82], [0.85, 0.38, 0.25], [1.00, 0.94, 0.88]],
                true, 1.4, false, false, 0.35,
            ),
            Species::Barracuda => i(
                "Барракуда", "barracuda", R::Rare, (3.0, 25.0), P::Trophy, B::Eel,
                [[0.42, 0.48, 0.52], [0.89, 0.93, 0.94], [0.29, 0.35, 0.39], [0.16, 0.21, 0.24]],
                true, 2.0, false, false, 1.3,
            ),
            Species::Dorado => i(
                "Корифена", "dorado", R::Rare, (4.0, 20.0), P::Trophy, B::Slim,
                [[0.09, 0.63, 0.38], [1.00, 0.88, 0.29], [0.13, 0.44, 0.88], [0.06, 0.38, 0.63]],
                false, 2.5, false, false, 1.1,
            ),
            Species::Moray => i(
                "Мурена", "moray", R::Rare, (2.0, 15.0), P::Science, B::Eel,
                [[0.48, 0.42, 0.16], [0.78, 0.69, 0.38], [0.35, 0.30, 0.11], [0.18, 0.15, 0.06]],
                false, 1.5, false, false, 1.4,
            ),
            Species::Grouper => i(
                "Групер", "grouper", R::Epic, (10.0, 80.0), P::Food, B::Tall,
                [[0.54, 0.29, 0.21], [0.88, 0.72, 0.56], [0.42, 0.20, 0.15], [0.29, 0.13, 0.09]],
                false, 3.0, false, false, 1.2,
            ),
            Species::Seahorse => i(
                "Морской конёк", "seahorse", R::Rare, (0.02, 0.08), P::Science, B::Seahorse,
                [[0.94, 0.69, 0.19], [1.00, 0.88, 0.56], [0.88, 0.50, 0.13], [0.63, 0.35, 0.06]],
                true, 0.6, false, false, 0.2,
            ),
            Species::Coelacanth => i(
                "Латимерия", "coelacanth", R::Legendary, (20.0, 80.0), P::Science, B::Slim,
                [[0.16, 0.25, 0.42], [0.35, 0.47, 0.63], [0.11, 0.18, 0.31], [0.78, 0.85, 0.91]],
                false, 4.0, true, false, 1.5,
            ),
            Species::Urchin => i(
                "Морской ёж", "urchin", R::Common, (0.1, 0.5), P::Food, B::Urchin,
                [[0.23, 0.14, 0.31], [0.42, 0.28, 0.53], [0.35, 0.22, 0.47], [0.12, 0.06, 0.19]],
                false, 0.0, false, false, 0.22,
            ),
            Species::Starfish => i(
                "Морская звезда", "starfish", R::Common, (0.1, 0.8), P::Trophy, B::Star,
                [[0.94, 0.44, 0.22], [1.00, 0.69, 0.44], [0.88, 0.31, 0.16], [1.00, 0.85, 0.63]],
                false, 0.0, false, false, 0.35,
            ),
            Species::Shrimp => i(
                "Креветка", "shrimp", R::Common, (0.02, 0.08), P::Food, B::Shrimp,
                [[0.94, 0.56, 0.50], [1.00, 0.82, 0.75], [0.88, 0.41, 0.35], [0.75, 0.28, 0.25]],
                true, 0.4, false, false, 0.2,
            ),
            Species::Amphipod => i(
                "Рачок-бокоплав", "amphipod", R::Common, (0.01, 0.03), P::Science, B::Shrimp,
                [[0.78, 0.69, 0.44], [0.94, 0.89, 0.72], [0.63, 0.53, 0.28], [0.50, 0.42, 0.20]],
                true, 0.0, false, false, 0.14,
            ),
            Species::Mussel => i(
                "Мидия", "mussel", R::Common, (0.03, 0.12), P::Food, B::Shell,
                [[0.14, 0.19, 0.31], [0.27, 0.35, 0.49], [0.10, 0.13, 0.22], [0.44, 0.53, 0.69]],
                true, 0.0, false, false, 0.17,
            ),
            Species::Scallop => i(
                "Гребешок", "scallop", R::Uncommon, (0.1, 0.4), P::Food, B::Shell,
                [[0.91, 0.54, 0.44], [1.00, 0.85, 0.75], [0.82, 0.41, 0.31], [0.72, 0.30, 0.24]],
                true, 0.8, false, false, 0.24,
            ),
            Species::Crab => i(
                "Краб", "crab", R::Common, (0.3, 1.5), P::Food, B::Crab,
                [[0.85, 0.27, 0.16], [0.96, 0.60, 0.44], [0.69, 0.19, 0.09], [0.54, 0.13, 0.06]],
                false, 0.3, false, false, 0.35,
            ),
            Species::BlueCrab => i(
                "Голубой краб", "bluecrab", R::Uncommon, (0.3, 1.2), P::Food, B::Crab,
                [[0.16, 0.44, 0.69], [0.66, 0.78, 0.85], [0.88, 0.44, 0.19], [0.10, 0.29, 0.50]],
                false, 0.8, false, false, 0.35,
            ),
            Species::HermitCrab => i(
                "Рак-отшельник", "hermitcrab", R::Uncommon, (0.05, 0.3), P::Trophy, B::Hermit,
                [[0.78, 0.42, 0.22], [0.94, 0.85, 0.69], [0.85, 0.31, 0.19], [0.63, 0.47, 0.28]],
                true, 0.2, false, false, 0.28,
            ),
            Species::Crayfish => i(
                "Лангуст", "crayfish", R::Uncommon, (0.5, 3.0), P::Food, B::Lobster,
                [[0.66, 0.29, 0.16], [0.94, 0.63, 0.38], [0.85, 0.44, 0.22], [1.00, 0.94, 0.75]],
                true, 1.2, false, false, 0.45,
            ),
            Species::Lobster => i(
                "Омар", "lobster", R::Rare, (1.0, 6.0), P::Food, B::Lobster,
                [[0.12, 0.20, 0.38], [0.75, 0.35, 0.23], [0.16, 0.29, 0.50], [0.06, 0.12, 0.24]],
                true, 2.0, false, false, 0.6,
            ),
            Species::MantisShrimp => i(
                "Рак-богомол", "mantisshrimp", R::Epic, (0.1, 0.4), P::Science, B::Shrimp,
                [[0.12, 0.63, 0.38], [0.94, 0.38, 0.19], [0.19, 0.63, 0.94], [0.94, 0.82, 0.19]],
                true, 1.5, false, false, 0.32,
            ),
            Species::SeaCucumber => i(
                "Морской огурец", "seacucumber", R::Uncommon, (0.2, 1.5), P::Science, B::Cucumber,
                [[0.35, 0.25, 0.19], [0.54, 0.42, 0.31], [0.44, 0.31, 0.22], [0.78, 0.60, 0.38]],
                false, 0.8, false, false, 0.35,
            ),
            Species::Octopus => i(
                "Осьминог", "octopus", R::Rare, (1.0, 10.0), P::Food, B::Octopus,
                [[0.72, 0.29, 0.31], [0.94, 0.66, 0.63], [0.60, 0.22, 0.25], [1.00, 0.85, 0.82]],
                false, 1.5, false, false, 0.6,
            ),
            Species::Squid => i(
                "Кальмар", "squid", R::Uncommon, (0.3, 3.0), P::Food, B::Squid,
                [[0.91, 0.63, 0.66], [1.00, 0.94, 0.94], [0.82, 0.47, 0.53], [0.66, 0.30, 0.38]],
                false, 1.5, false, false, 0.6,
            ),
            Species::Jellyfish => i(
                "Медуза", "jellyfish", R::Uncommon, (0.2, 2.0), P::Science, B::Jelly,
                [[0.56, 0.69, 0.97], [0.88, 0.93, 1.00], [0.72, 0.56, 0.94], [0.96, 0.72, 0.94]],
                false, 0.6, false, true, 0.5,
            ),
            Species::Nautilus => i(
                "Наутилус", "nautilus", R::Epic, (0.4, 1.3), P::Science, B::Hermit,
                [[0.96, 0.91, 0.85], [1.00, 0.98, 0.94], [0.88, 0.66, 0.56], [0.75, 0.31, 0.19]],
                true, 3.0, false, false, 0.4,
            ),
        }
    }
}

impl Species {
    /// Не рыба: ёж, звезда, рак, моллюск, медуза.
    pub fn animal(self) -> bool {
        use Body as B;
        !matches!(self.info().body, B::Slim | B::Tall | B::Round | B::Sword | B::Flat | B::Eel | B::Seahorse)
    }

    /// Где водится (просьба пользователя 2026-12-04: половина — в Янтарный Лес).
    pub fn home(self) -> Home {
        use Species as S;
        match self {
            S::GoldenCarp | S::Moonfish | S::Glassfish | S::DreamEel | S::Salmon | S::Anchovy | S::Herring | S::Cod | S::Flounder | S::SeaBass | S::Triggerfish | S::Grouper | S::Coelacanth => Home::Amber,
            S::Crayfish | S::Shrimp | S::Amphipod | S::Mussel | S::HermitCrab | S::Crab | S::Jellyfish | S::Nautilus | S::Scallop | S::SeaCucumber => Home::Amber,
            S::AmberCarp | S::AmberCrab => Home::Amber,
            _ => Home::Sea,
        }
    }

    pub fn amber(self) -> bool {
        self.home() == Home::Amber
    }

    /// Живёт на дне: на удочку не клюёт, берут руками.
    pub fn bottom(self) -> bool {
        use Body as B;
        self != Species::Nautilus
            && matches!(self.info().body, B::Urchin | B::Star | B::Shrimp | B::Shell | B::Crab | B::Hermit | B::Lobster | B::Cucumber | B::Octopus)
    }

    /// Сам ползает по дну: (скорость м/с, боком ли). Остальные сидят.
    pub fn crawl(self) -> Option<(f32, bool)> {
        use Body as B;
        match self.info().body {
            B::Crab => Some((0.35, true)),
            B::Hermit => Some((0.12, false)),
            B::Lobster => Some((0.2, false)),
            B::Shrimp => Some((0.3, false)),
            B::Octopus => Some((0.25, false)),
            _ => None,
        }
    }
}

/// Кто сидит на дне на этой глубине. `roll` — случайное 0..1.
pub fn pick_bottom(depth: f32, night: bool, roll: f32) -> Option<Species> {
    let ok = |s: &Species| s.bottom() && !s.amber() && depth >= s.info().depth && (!s.info().night || night);
    let total: f32 = Species::ALL.into_iter().filter(ok).map(|s| s.info().rarity.weight()).sum();
    let mut x = roll * total;
    let mut last = None;
    for s in Species::ALL.into_iter().filter(ok) {
        last = Some(s);
        x -= s.info().rarity.weight();
        if x <= 0.0 {
            break;
        }
    }
    last
}

/// Жареные рыбы: (имя, id, сытность).
impl Species {
    fn cooked(self) -> (&'static str, &'static str, f32) {
        match self {
            Species::Sardine => ("Жареная сардина", "cooked_sardine", 22.0),
            Species::Mackerel => ("Жареная скумбрия", "cooked_mackerel", 32.0),
            Species::Clownfish => ("Жареная рыба-клоун", "cooked_clownfish", 20.0),
            Species::Puffer => ("Жареный иглобрюх", "cooked_puffer", 26.0),
            Species::Angelfish => ("Жареная рыба-ангел", "cooked_angelfish", 26.0),
            Species::Snapper => ("Жареный луциан", "cooked_snapper", 40.0),
            Species::Tuna => ("Жареный тунец", "cooked_tuna", 70.0),
            Species::Swordfish => ("Жареная рыба-меч", "cooked_swordfish", 80.0),
            Species::Ray => ("Жареный скат", "cooked_ray", 50.0),
            Species::Moonfish => ("Жареная лунная рыба", "cooked_moonfish", 48.0),
            Species::Glassfish => ("Жареная стеклянная рыбка", "cooked_glassfish", 24.0),
            Species::DreamEel => ("Жареный сонный угорь", "cooked_dreameel", 55.0),
            Species::GoldenCarp => ("Жареный золотой карась", "cooked_goldcarp", 100.0),
            Species::Anchovy => ("Жареный анчоус", "cooked_anchovy", 16.0),
            Species::Herring => ("Жареная сельдь", "cooked_herring", 26.0),
            Species::Cod => ("Жареная треска", "cooked_cod", 44.0),
            Species::Flounder => ("Жареная камбала", "cooked_flounder", 36.0),
            Species::SeaBass => ("Жареный сибас", "cooked_seabass", 46.0),
            Species::BlueTang => ("Жареная рыба-хирург", "cooked_bluetang", 24.0),
            Species::Parrotfish => ("Жареная рыба-попугай", "cooked_parrotfish", 34.0),
            Species::Salmon => ("Жареный лосось", "cooked_salmon", 56.0),
            Species::Triggerfish => ("Жареный спинорог", "cooked_triggerfish", 32.0),
            Species::Lionfish => ("Жареная крылатка", "cooked_lionfish", 36.0),
            Species::Barracuda => ("Жареная барракуда", "cooked_barracuda", 60.0),
            Species::Dorado => ("Жареная корифена", "cooked_dorado", 62.0),
            Species::Moray => ("Жареная мурена", "cooked_moray", 48.0),
            Species::Grouper => ("Жареный групер", "cooked_grouper", 75.0),
            Species::Seahorse => ("Сушёный морской конёк", "cooked_seahorse", 8.0),
            Species::Coelacanth => ("Жареная латимерия", "cooked_coelacanth", 90.0),
            Species::Urchin => ("Печёный морской ёж", "cooked_urchin", 22.0),
            Species::Starfish => ("Печёная морская звезда", "cooked_starfish", 12.0),
            Species::Shrimp => ("Жареная креветка", "cooked_shrimp", 18.0),
            Species::Amphipod => ("Жареный рачок", "cooked_amphipod", 8.0),
            Species::Mussel => ("Жареная мидия", "cooked_mussel", 18.0),
            Species::Scallop => ("Жареный гребешок", "cooked_scallop", 30.0),
            Species::Crab => ("Жареный краб", "cooked_crab", 38.0),
            Species::BlueCrab => ("Жареный голубой краб", "cooked_bluecrab", 42.0),
            Species::HermitCrab => ("Жареный рак-отшельник", "cooked_hermitcrab", 20.0),
            Species::Crayfish => ("Жареный лангуст", "cooked_crayfish", 48.0),
            Species::Lobster => ("Жареный омар", "cooked_lobster", 66.0),
            Species::MantisShrimp => ("Жареный рак-богомол", "cooked_mantisshrimp", 34.0),
            Species::SeaCucumber => ("Жареный морской огурец", "cooked_seacucumber", 20.0),
            Species::Octopus => ("Жареный осьминог", "cooked_octopus", 54.0),
            Species::Squid => ("Жареный кальмар", "cooked_squid", 42.0),
            Species::Jellyfish => ("Сушёная медуза", "cooked_jellyfish", 6.0),
            Species::Nautilus => ("Жареный наутилус", "cooked_nautilus", 36.0),
            Species::AmberCarp => ("Жареный янтарный карп", "cooked_ambercarp", 70.0),
            Species::AmberCrab => ("Жареный янтарный краб", "cooked_ambercrab", 40.0),
        }
    }
    pub fn cooked_name(self) -> &'static str {
        self.cooked().0
    }
    pub fn cooked_id(self) -> &'static str {
        self.cooked().1
    }
    pub fn cooked_hunger(self) -> f32 {
        self.cooked().2
    }
}

impl Rarity {
    pub fn name(self) -> &'static str {
        match self {
            Rarity::Common => "обычная",
            Rarity::Uncommon => "необычная",
            Rarity::Rare => "редкая",
            Rarity::Epic => "эпическая",
            Rarity::Legendary => "легендарная",
        }
    }

    /// Насколько часто клюёт (вес при выборе).
    /// Цвет редкости: рамка планки, имя в карточке улова.
    pub fn color(self) -> [f32; 3] {
        match self {
            Rarity::Common => [0.85, 0.92, 1.0],
            Rarity::Uncommon => [0.40, 1.0, 0.45],
            Rarity::Rare => [0.30, 0.70, 1.0],
            Rarity::Epic => [0.85, 0.40, 1.0],
            Rarity::Legendary => [1.0, 0.78, 0.15],
        }
    }

    pub fn weight(self) -> f32 {
        match self {
            Rarity::Common => 50.0,
            Rarity::Uncommon => 22.0,
            Rarity::Rare => 9.0,
            Rarity::Epic => 3.5,
            Rarity::Legendary => 0.8,
        }
    }

}

impl Purpose {
    pub fn name(self) -> &'static str {
        match self {
            Purpose::Food => "еда",
            Purpose::Science => "наука",
            Purpose::Trophy => "трофей",
        }
    }
}

/// Сочнее цвет: насыщенность ×1,35 и чуть светлее (модели и иконки рыб).
pub fn vivid(c: [f32; 3]) -> [f32; 3] {
    let gray = (c[0] + c[1] + c[2]) / 3.0;
    c.map(|v| ((gray + (v - gray) * 1.35) * 1.08).clamp(0.0, 1.0))
}

/// Настройки мини-игры для пойманной рыбы.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Challenge {
    /// Скорость индикатора: длин планки в секунду.
    pub speed: f32,
    /// Половина зелёной зоны и половина жёлтой (вместе с зелёной), доли планки.
    pub green: f32,
    pub yellow: f32,
    /// Как быстро зона сама ездит по планке (у редких рыб), длин в секунду.
    pub drift: f32,
}

/// Чем реже, тяжелее и «ценнее» рыба, тем быстрее индикатор и уже зелёная зона.
pub fn challenge(s: Species, mass: f32) -> Challenge {
    let info = s.info();
    let r = info.rarity as usize as f32;
    let heavy = ((mass - info.mass.0) / (info.mass.1 - info.mass.0).max(0.01)).clamp(0.0, 1.0);
    let purpose = match info.purpose {
        Purpose::Food => 1.0,
        Purpose::Science => 1.12,
        Purpose::Trophy => 1.25,
    };
    let speed = (0.7 + r * 0.22) * (1.0 + heavy * 0.35) * purpose;
    let green = (0.075 - r * 0.011).max(0.03);
    Challenge {
        speed,
        green,
        yellow: green + 0.08 - r * 0.006,
        drift: [0.0, 0.05, 0.12, 0.2, 0.28][info.rarity as usize],
    }
}

/// Какая рыба клюнула. `roll` и `roll2` — случайные 0..1, `near` — живая рыба у поплавка.
pub fn pick(depth: f32, night: bool, near: Option<Species>, roll: f32, roll2: f32) -> (Species, f32) {
    pick_lucky(depth, night, near, 1.0, false, roll, roll2)
}

/// То же, но редкие и выше клюют в `luck` раз чаще (серия уловов).
pub fn pick_lucky(
    depth: f32,
    night: bool,
    near: Option<Species>,
    luck: f32,
    amber: bool,
    roll: f32,
    roll2: f32,
) -> (Species, f32) {
    // Пруды Янтарного Леса мелкие: глубину не спрашиваем, на удочку идут и донные (раки, крабы).
    let ok = |s: &Species| {
        let i = s.info();
        if amber {
            return s.amber() && (!i.night || night);
        }
        !s.amber() && !s.bottom() && depth >= i.depth && (!i.night || night)
    };
    let weight = |s: Species| {
        let i = s.info();
        let mut w = i.rarity.weight();
        if Some(s) == near {
            w *= 4.0;
        }
        // В глубокой воде редкие клюют чаще.
        if depth > 3.0 && i.rarity >= Rarity::Rare {
            w *= 1.6;
        }
        if i.rarity >= Rarity::Rare {
            w *= luck;
        }
        w
    };
    let pool: Vec<Species> = Species::ALL.into_iter().filter(ok).collect();
    let total: f32 = pool.iter().map(|s| weight(*s)).sum();
    let mut x = roll * total;
    let mut chosen = pool[0];
    for s in pool {
        x -= weight(s);
        if x <= 0.0 {
            chosen = s;
            break;
        }
    }
    let (lo, hi) = chosen.info().mass;
    // Тяжёлые попадаются реже: квадрат случайного числа.
    let mass = lo + (hi - lo) * roll2 * roll2;
    (chosen, (mass * 100.0).round() / 100.0)
}

/// Куда остановилась стрелка: 0 — красная, 1 — жёлтая, 2 — зелёная.
pub fn zone(pos: f32, center: f32, c: &Challenge) -> u8 {
    let d = (pos - center).abs();
    if d <= c.green {
        2
    } else if d <= c.yellow {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_unique_and_zones_sane() {
        let mut ids: Vec<_> = Species::ALL.iter().map(|s| s.info().id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), Species::ALL.len());
        for s in Species::ALL {
            let i = s.info();
            let c = challenge(s, i.mass.1);
            assert!(c.green > 0.0 && c.yellow > c.green && c.yellow < 0.3, "{s:?}");
            assert!(c.speed > 0.5 && c.speed < 3.0);
        }
    }

    #[test]
    fn rarer_is_harder() {
        let a = challenge(Species::Sardine, 0.1);
        let b = challenge(Species::GoldenCarp, 3.0);
        assert!(b.speed > a.speed && b.green < a.green);
    }

    #[test]
    fn shallow_day_gives_only_shallow_fish() {
        for k in 0..200 {
            let (s, m) = pick(0.3, false, None, k as f32 / 200.0, 0.5);
            let i = s.info();
            assert!(i.depth <= 0.3 && !i.night, "{s:?}");
            assert!(m >= i.mass.0 && m <= i.mass.1);
        }
    }

    /// Донных не поймать на удочку, зато все находятся на дне; жареные id не повторяются.
    #[test]
    fn bottom_dwellers_come_from_the_floor_only() {
        let mut found = std::collections::HashSet::new();
        for k in 0..20_000 {
            let r = (k as f32 + 0.5) / 20_000.0;
            assert!(!pick(8.0, true, None, r, 0.5).0.bottom());
            let s = pick_bottom(8.0, true, r).unwrap();
            assert!(s.bottom());
            found.insert(s);
        }
        assert_eq!(found.len(), Species::ALL.into_iter().filter(|s| s.bottom() && !s.amber()).count());
        let shallow = (0..100).filter_map(|k| pick_bottom(0.1, false, k as f32 / 100.0));
        assert!(shallow.into_iter().all(|s| s.info().depth <= 0.1));
        let cooked: std::collections::HashSet<_> = Species::ALL.iter().map(|s| s.cooked_id()).collect();
        assert_eq!(cooked.len(), Species::ALL.len());
    }

    #[test]
    fn zones() {
        let c = Challenge { speed: 1.0, green: 0.05, yellow: 0.12, drift: 0.0 };
        assert_eq!(zone(0.5, 0.5, &c), 2);
        assert_eq!(zone(0.6, 0.5, &c), 1);
        assert_eq!(zone(0.9, 0.5, &c), 0);
    }
}
