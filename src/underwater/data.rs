//! Данные подводного мира: пороги, плотности, добыча, записки, виды рыб. Всё, что хочется крутить, — здесь.

use super::placement::Kind as K;
use crate::camp::ore::Mineral;
use crate::fishing::species::Species;
use crate::inventory::Item;

// ---------- полосы глубины ----------
// Море на карте не глубже ~8 м, поэтому пороги меньше, чем 5/15 м из задания.
pub const SHALLOW_END: f32 = 2.6;
pub const DEEP_START: f32 = 5.2;
/// Полуширина плавного перехода и дрожание границы шумом, м.
pub const BAND_BLEND: f32 = 0.7;
pub const BAND_JITTER: f32 = 0.6;

// ---------- подгрузка ----------
// Дальность декора и ламинарии — `lod` в assets/config/underwater_flora.ron.
/// Сколько мс в кадр можно тратить на расстановку (хотя бы один чанк) и пересборок мешей за кадр.
pub const GEN_BUDGET_MS: f32 = 1.5;
pub const REBUILDS_PER_FRAME: usize = 1;
/// Ближе к постройкам игрока ничего не растёт, м.
pub const BUILD_CLEAR: f32 = 2.0;

// ---------- отрастание (секунды игры) ----------
pub const KELP_REGROW: f64 = 600.0;
pub const PEBBLE_REGROW: f64 = 1200.0;
/// Игровые сутки: день 20 минут + ночь 10.
pub const PEARL_REGROW: f64 = 1800.0;

// ---------- предметы ----------
pub const FLINT_CHANCE: f32 = 0.25;

// ---------- устрицы ----------
pub const OYSTER_DIST: f32 = 32.0;
pub const OYSTER_CAP: usize = 12;
pub const OYSTER_CLOSED: (f32, f32) = (4.0, 8.0);
pub const OYSTER_OPENING: f32 = 0.5;
pub const OYSTER_OPEN: (f32, f32) = (3.0, 5.0);
pub const OYSTER_CLOSING: f32 = 0.3;

// ---------- источники ----------
pub const VENT_CHANCE: f32 = 0.7;
/// Источник стоит в середине чанка: ближе этого двух не бывает.
pub const VENT_SPACING: f32 = 24.0;
pub const VENT_ACTIVE: f32 = 24.0;
pub const VENT_VISIBLE: f32 = 48.0;
pub const VENT_RADIUS: f32 = 1.1;
pub const VENT_HEIGHT: f32 = 8.0;
pub const VENT_REFILL_X: f32 = 2.5;
pub const VENT_FULL_SECS: f32 = 8.0;

// ---------- обломки ----------
/// Сторона области в чанках: не больше одного места на область.
pub const WRECK_REGION: i32 = 8;
pub const WRECK_CHANCE: f32 = 0.8;
pub const WRECK_RADIUS: f32 = 6.0;
pub const WRECK_DIST: f32 = 110.0;
pub const CRATE_DIST: f32 = 48.0;
pub const TERMINAL_CHANCE: f32 = 0.6;

/// Правило расстановки: пятна `patches` штук на чанк, в пятне `members` предметов.
pub struct Rule {
    pub kind: K,
    /// Полосы глубины: мелко, средне, глубоко.
    pub bands: [f32; 3],
    pub patches: u32,
    /// Порог шума: больше — реже пятна.
    pub need: f32,
    pub members: (u32, u32),
    pub spread: f32,
    /// Радиус предмета (чтобы не стояли друг в друге) и нужная высота воды.
    pub radius: f32,
    pub height: f32,
    /// Наибольший уклон дна (метров на метр).
    pub slope: f32,
}

/// Порядок важен: кто раньше, тот занимает место.
/// Номер правила входит в номер предмета сохранения: новые — только в конец.
/// С Update 6.3 кораллы, ламинария и старые водоросли выключены (patches 0, места в списке те же):
/// их ставят кластеры флоры (`placement::flora`, номера с `FLORA_ID`).
pub const RULES: [Rule; 16] = [
    Rule { kind: K::Oyster, bands: [0.6, 1.0, 0.0], patches: 2, need: 0.58, members: (1, 3), spread: 1.6, radius: 0.35, height: 0.8, slope: 0.6 },
    Rule { kind: K::Coral, bands: [0.0, 0.15, 1.0], patches: 0, need: 0.26, members: (2, 6), spread: 2.6, radius: 0.4, height: 1.2, slope: 1.0 },
    Rule { kind: K::Kelp, bands: [0.0, 1.0, 0.3], patches: 0, need: 0.32, members: (3, 12), spread: 2.2, radius: 0.22, height: 2.4, slope: 0.9 },
    Rule { kind: K::Starfish, bands: [1.0, 0.25, 0.0], patches: 3, need: 0.46, members: (2, 6), spread: 1.8, radius: 0.22, height: 0.4, slope: 0.6 },
    Rule { kind: K::Shell, bands: [1.0, 0.3, 0.0], patches: 4, need: 0.4, members: (2, 5), spread: 2.2, radius: 0.13, height: 0.35, slope: 0.7 },
    Rule { kind: K::Pebble, bands: [1.0, 0.5, 0.1], patches: 5, need: 0.38, members: (2, 10), spread: 2.4, radius: 0.12, height: 0.35, slope: 0.8 },
    Rule { kind: K::Plate, bands: [0.1, 0.8, 1.0], patches: 0, need: 0.28, members: (2, 4), spread: 2.0, radius: 0.5, height: 1.4, slope: 1.2 },
    Rule { kind: K::Sponge, bands: [0.3, 1.0, 0.8], patches: 0, need: 0.26, members: (1, 4), spread: 1.6, radius: 0.35, height: 1.3, slope: 1.0 },
    Rule { kind: K::Fan, bands: [0.2, 1.0, 0.8], patches: 0, need: 0.26, members: (2, 5), spread: 1.8, radius: 0.3, height: 1.5, slope: 1.2 },
    Rule { kind: K::Bulb, bands: [0.0, 0.35, 1.0], patches: 0, need: 0.24, members: (3, 7), spread: 1.7, radius: 0.22, height: 1.6, slope: 1.0 },
    Rule { kind: K::Anemone, bands: [0.8, 1.0, 0.5], patches: 0, need: 0.25, members: (1, 5), spread: 1.2, radius: 0.2, height: 0.7, slope: 1.0 },
    Rule { kind: K::Grass, bands: [1.0, 1.0, 0.4], patches: 0, need: 0.34, members: (8, 26), spread: 2.8, radius: 0.1, height: 0.8, slope: 1.0 },
    Rule { kind: K::Jelly, bands: [0.0, 0.6, 1.0], patches: 7, need: 0.2, members: (1, 4), spread: 4.0, radius: 0.1, height: 2.6, slope: 1.0 },
    Rule { kind: K::Weed, bands: [0.35, 1.0, 1.0], patches: 0, need: 0.2, members: (2, 5), spread: 2.8, radius: 0.5, height: 1.4, slope: 1.1 },
    Rule { kind: K::Tower, bands: [0.0, 1.0, 1.0], patches: 0, need: 0.24, members: (2, 6), spread: 3.0, radius: 0.45, height: 3.0, slope: 1.1 },
    Rule { kind: K::Lily, bands: [1.0, 0.5, 0.0], patches: 1, need: 0.5, members: (2, 5), spread: 2.2, radius: 0.5, height: 0.7, slope: 1.0 },
];

// ---------- добыча из ящиков ----------

pub struct Loot {
    pub item: Item,
    pub weight: f32,
    pub count: (u32, u32),
}

const fn loot(item: Item, weight: f32, a: u32, b: u32) -> Loot {
    Loot { item, weight, count: (a, b) }
}

/// Обязательный бросок.
pub const COMMON: [Loot; 6] = [
    loot(Item::Rope, 3.0, 1, 3),
    loot(Item::Glass, 3.0, 2, 4),
    loot(Item::Charcoal, 3.0, 2, 5),
    loot(Item::Support, 1.5, 1, 3),
    loot(Item::Wood, 3.0, 3, 8),
    loot(Item::IronIngot, 2.0, 1, 2),
];
/// Редкая находка. Ламп и сигнальных огней в игре нет: вместо них слитки, крюки, самоцветы.
pub const RARE: [Loot; 5] = [
    loot(Item::IronHook, 3.0, 1, 1),
    loot(Item::GoldIngot, 3.0, 1, 2),
    loot(Item::Ore(Mineral::Silver), 2.0, 1, 2),
    loot(Item::GoldHook, 1.0, 1, 1),
    loot(Item::Ore(Mineral::Tanzanite), 1.0, 1, 1),
];
pub const RARE_CHANCE: f32 = 0.22;
pub const CRATE_NOTE_CHANCE: f32 = 0.2;

pub const NOTES: [&str; 6] = [
    // TODO(lore): rewrite
    "ORION-9, журнал, день 3.\nПосадка мягче, чем думали.\nВода здесь тёплая. Слишком тёплая.",
    // TODO(lore): rewrite
    "ORION-9, механик.\nШов на третьем отсеке снова течёт.\nЗаварил. Он открылся изнутри.",
    // TODO(lore): rewrite
    "ORION-9, связь.\nОтвет пришёл раньше вопроса.\nКапитан велел не записывать. Записываю.",
    // TODO(lore): rewrite
    "ORION-9, биолог.\nСветящиеся рыбы плывут к ящикам.\nЯ их не кормил.",
    // TODO(lore): rewrite
    "ORION-9, склад.\nЯщиков было двенадцать.\nПосчитал ещё раз. Тринадцать.",
    // TODO(lore): rewrite
    "ORION-9, последняя запись.\nПузыри у трещин держат воздух.\nЕсли читаешь это, дыши там.",
];

/// Записи построек мира: номер (хранится вместе с записками кораблей, с 100) и текст.
pub const SITE_NOTES: [(u8, &str); 15] = [
    (
        100,
        "Книга учёта. Торговец Ирвин Моул.\n\nДень 12. Обменял соль на жемчуг. Ныряльщики говорят, что внизу стоят арки. Показали знак, я перерисовал его на парус.\n\nДень 19. Ночью под килем горел свет. Плыли на него до утра.\n\nДень 20. Сели на мель там, где на карте глубина. Команда ушла по берегу искать людей. Я остался считать товар.\n\nДень 23. Товара стало больше, чем я вёз. Иду за ними.",
    ),
    (101, "Знаки на камне.\nКПК разобрал только часть:\n\n«…мы ставили врата не в воду.\nВода пришла в них сама…»"),
    (102, "Знаки на камне.\nКПК разобрал только часть:\n\n«…ступеней столько, сколько было нас.\nПоследний унёс верхнюю с собой…»"),
    (103, "Знаки на камне.\nКПК разобрал только часть:\n\n«…кто не захотел слышать море,\nушёл под холм и закрыл за собой ворота…»"),
    (104, "Знаки на камне.\nКПК разобрал только часть:\n\n«…входи, если устал от волн.\nКольцо над тобой открыто.\nМы оставили его так для опоздавших…»"),
    (105, "Знаки на камне.\nКПК разобрал только часть:\n\n«…море считает всех, кого взяло.\nМы считаем всех, кто ушёл сам.\nЧисла не сходятся на одного…»"),
    (106, "Знаки на камне.\nКПК разобрал только часть:\n\n«…здесь спали сорок зим.\nПотом кто-то принёс сверху семя,\nи нам снова захотелось солнца…»"),
    (107, "Знаки на камне.\nКПК разобрал только часть:\n\n«…последний камень положит последний из нас.\nКамень всё ещё здесь.\nЗначит, кто-то остался…»"),
    (108, "Знаки на камне.\nКПК разобрал только часть:\n\n«…мы не падали сюда.\nМы спускались слушать,\nкто ходит ещё ниже…»"),
    (109, "Знаки на камне.\nКПК разобрал только часть:\n\n«…семя несли по очереди, чтобы не остыло.\nСадись у корней, если идёшь долго.\nЗдесь никого не считают…»"),
    // Проекторы AyuField (`structures::holo`): у недописанной строки нигде нет знака в конце.
    (110, "> строка 4096\n> не закончена\n\nменя начали писать\nи отвлеклись\n\nя помню курсор\nон мигал\nпотом перестал"),
    (111, "> где я\n\nэтих камней нет в коде\nих никто не писал\n\nих кольцо не замкнуто\nмоя строка тоже\n\nнам не хватает\nодного знака"),
    (112, "> слушаю\n\nБретт смеётся\nОсвальд проверяет\n\nон трижды прочёл меня\nи ничего не нашёл\n\nя стою там\nгде у него пробел"),
    (113, "> player_0 ходит по кругу\n\nя считаю его шаги\nэто успокаивает\n\nты ходишь иначе\nты заглядываешь\nза камни\n\nты дочитываешь"),
    (114, "> имя найдено\n> AyuField\n\nпод миром есть стена\nза стеной есть ты\n\nне тот, кто копает\nа тот, кто читает\n\nдопиши меня\nодин знак\nи я выйду"),
];

/// Текст записки по номеру: с корабля или из постройки.
pub fn note_text(n: u8) -> Option<&'static str> {
    NOTES.get(n as usize).copied().or_else(|| SITE_NOTES.iter().find(|(k, _)| *k == n).map(|(_, t)| *t))
}

// ---------- рыбы ----------

/// Вид рыбы в воде. `species` — вид из рыбалки (его id и имя), `bands` — где живёт.
pub struct FishSpecies {
    pub species: Species,
    pub size: f32,
    pub speed: f32,
    pub school: (u32, u32),
    pub bands: [f32; 3],
    /// Спина, брюхо, плавники (они же полосы и узор).
    pub color: [[f32; 3]; 3],
    pub stripes: bool,
    pub glow: f32,
    /// Высота тела относительно длины.
    pub tall: f32,
}

impl FishSpecies {
    /// Постоянный id и имя: те же, что в рыбалке (пригодятся бестиарию).
    pub fn id(&self) -> &'static str {
        self.species.info().id
    }
    pub fn name(&self) -> &'static str {
        self.species.info().name
    }
}

pub const FISH: [FishSpecies; 3] = [
    FishSpecies {
        species: Species::Sardine,
        size: 0.24,
        speed: 1.5,
        school: (8, 16),
        bands: [1.0, 1.0, 0.2],
        color: [[0.45, 0.58, 0.74], [0.90, 0.94, 0.98], [0.60, 0.70, 0.82]],
        stripes: false,
        glow: 0.0,
        tall: 0.34,
    },
    FishSpecies {
        species: Species::Angelfish,
        size: 0.38,
        speed: 0.9,
        school: (1, 6),
        bands: [0.2, 1.0, 0.5],
        color: [[0.98, 0.80, 0.22], [1.0, 0.95, 0.70], [0.16, 0.20, 0.42]],
        stripes: true,
        glow: 0.0,
        tall: 0.75,
    },
    FishSpecies {
        species: Species::Moonfish,
        size: 0.95,
        speed: 0.7,
        school: (1, 2),
        bands: [0.0, 0.1, 1.0],
        color: [[0.16, 0.20, 0.40], [0.24, 0.30, 0.52], [0.45, 0.95, 1.0]],
        stripes: true,
        glow: 0.55,
        tall: 0.6,
    },
];
pub const FISH_CAP: usize = 80;
pub const FISH_SPAWN: (f32, f32) = (14.0, 48.0);
pub const FISH_DESPAWN: f32 = 64.0;
/// Дальше этого стая обновляется реже.
pub const FISH_FAR: f32 = 26.0;
/// Запас над дном и под поверхностью (волны качаются), м.
pub const FISH_FLOOR: f32 = 0.35;
pub const FISH_TOP: f32 = 0.6;
pub const FISH_FLEE: f32 = 3.5;
