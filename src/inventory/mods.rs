//! Улучшения предмета с наковальни (этап 8): уровни частей и своё имя. Чистые данные и таблицы,
//! окно и правила ковки — `src/anvil.rs`.
//!
//! Части инструмента: 0 лезвие, 1 рукоять. Части удочки: 0 крюк, 1 ствол, 2 вставки.
//! Уровень части — номер в `Material::ALL` (у нового предмета 0 — дерево); он пишется в сохранения,
//! поэтому новые материалы — только в конец списка. Сила части считается по `Material::rank`:
//! у панциря улитки (Part 3) номер 10, а сила между железом и золотом.

use super::Item;
use crate::camp::ore::Mineral;
use std::collections::HashSet;
use std::sync::Mutex;

/// Лестница материалов от дерева до танзанита (выбор пользователя 2026-11-24), выше —
/// бенитоит и пейнит (просьба 2026-12-04: «ещё пара уровней после танзанита»).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Material {
    Wood,
    Stone,
    Iron,
    Gold,
    Pyrite,
    Ruby,
    Emerald,
    Tanzanite,
    Benitoite,
    Painite,
    /// Панцирь улитки (Part 3): только рукояти и вставки, сила между железом и золотом.
    SnailShell,
}

/// Темп взмаха — один для всех инструментов.
pub const SWING: f32 = 1.1;

pub const BLADE: usize = 0;
pub const HANDLE: usize = 1;
pub const HOOK: usize = 0;
pub const SHAFT: usize = 1;
pub const INSERT: usize = 2;
/// Уровень железа: инструменты из старых сохранений (были стальные).
pub const IRON: u8 = 2;

impl Material {
    pub const ALL: [Material; 11] = [
        Material::Wood,
        Material::Stone,
        Material::Iron,
        Material::Gold,
        Material::Pyrite,
        Material::Ruby,
        Material::Emerald,
        Material::Tanzanite,
        Material::Benitoite,
        Material::Painite,
        Material::SnailShell,
    ];

    /// Лестница лезвий: всё, кроме панциря, по порядку силы.
    pub const BLADES: [Material; 10] = [
        Material::Wood,
        Material::Stone,
        Material::Iron,
        Material::Gold,
        Material::Pyrite,
        Material::Ruby,
        Material::Emerald,
        Material::Tanzanite,
        Material::Benitoite,
        Material::Painite,
    ];

    pub fn of(level: u8) -> Material {
        Self::ALL[(level as usize).min(Self::ALL.len() - 1)]
    }

    pub fn level(self) -> u8 {
        self as u8
    }

    /// Сила материала на лестнице (дерево 0 … пейнит 9). Обычно равна номеру; панцирь улитки —
    /// средний уровень, между железом (2) и золотом (3). По ней сравнивают «лучше/хуже» и считают статы.
    pub fn rank(self) -> f32 {
        match self {
            Material::SnailShell => 2.5,
            m => m as u8 as f32,
        }
    }

    /// Годится на лезвие (панцирь улитки — нет: только рукояти и вставки).
    pub fn blade_ok(self) -> bool {
        self != Material::SnailShell
    }

    /// Из какого предмета делается часть.
    pub fn item(self) -> Item {
        match self {
            Material::Wood => Item::Wood,
            Material::Stone => Item::Stone,
            Material::Iron => Item::IronIngot,
            Material::Gold => Item::GoldIngot,
            Material::Pyrite => Item::Ore(Mineral::Pyrite),
            Material::Ruby => Item::Ore(Mineral::Ruby),
            Material::Emerald => Item::Ore(Mineral::Emerald),
            Material::Tanzanite => Item::Ore(Mineral::Tanzanite),
            Material::Benitoite => Item::Ore(Mineral::Benitoite),
            Material::Painite => Item::Ore(Mineral::Painite),
            Material::SnailShell => Item::SnailShell,
        }
    }

    pub fn from_item(item: Item) -> Option<Material> {
        // Кленовая древесина и чернит — те же дерево и камень (`Item::fits`).
        Self::ALL.into_iter().find(|m| item.fits(m.item()))
    }

    /// Где искать (строка окна наковальни).
    pub fn found_at(self) -> &'static str {
        match self {
            Material::Wood => "деревья",
            Material::Stone => "камни на суше",
            Material::Iron => "железная руда, шахта с 1 этажа",
            Material::Gold => "золотая руда, шахта с 4 этажа",
            Material::Pyrite => "шахта с 4 этажа, подводные туннели",
            Material::Ruby => "шахта со 2 этажа",
            Material::Emerald | Material::Tanzanite => "шахта с 4 этажа",
            Material::Benitoite | Material::Painite => "шахта, этажи 6 и 7",
            Material::SnailShell => "улитки",
        }
    }

    /// Прилагательное мужского или женского рода.
    pub fn adjective(self, fem: bool) -> &'static str {
        match (self, fem) {
            (Material::Wood, false) => "Деревянный",
            (Material::Wood, true) => "Деревянная",
            (Material::Stone, false) => "Каменный",
            (Material::Stone, true) => "Каменная",
            (Material::Iron, false) => "Железный",
            (Material::Iron, true) => "Железная",
            (Material::Gold, false) => "Золотой",
            (Material::Gold, true) => "Золотая",
            (Material::Pyrite, false) => "Пиритовый",
            (Material::Pyrite, true) => "Пиритовая",
            (Material::Ruby, false) => "Рубиновый",
            (Material::Ruby, true) => "Рубиновая",
            (Material::Emerald, false) => "Изумрудный",
            (Material::Emerald, true) => "Изумрудная",
            (Material::Tanzanite, false) => "Танзанитовый",
            (Material::Tanzanite, true) => "Танзанитовая",
            (Material::Benitoite, false) => "Бенитоитовый",
            (Material::Benitoite, true) => "Бенитоитовая",
            (Material::Painite, false) => "Пейнитовый",
            (Material::Painite, true) => "Пейнитовая",
            (Material::SnailShell, false) => "Панцирный",
            (Material::SnailShell, true) => "Панцирная",
        }
    }

    /// Основной цвет; `None` — железо: сталь на картинках и моделях остаётся как есть.
    pub fn tint(self) -> Option<[f32; 3]> {
        Some(match self {
            Material::Wood => [0.62, 0.42, 0.22],
            Material::Stone => [0.50, 0.49, 0.47],
            Material::Iron => return None,
            Material::Gold => [0.98, 0.72, 0.14],
            Material::Pyrite => [0.80, 0.76, 0.38],
            Material::Ruby => [0.88, 0.14, 0.18],
            Material::Emerald => [0.15, 0.70, 0.32],
            Material::Tanzanite => [0.50, 0.20, 0.86],
            Material::Benitoite => [0.22, 0.45, 0.98],
            Material::Painite => [0.62, 0.14, 0.10],
            // Карамельный с кремовым, как раковина улитки (в модели ещё тёмные завитки).
            Material::SnailShell => [0.90, 0.70, 0.46],
        })
    }

    /// Прочность инструмента с лезвием из этого материала (просьба 2026-12-04: дерево 100 …
    /// танзанит 2600 и выше).
    pub fn wear(self) -> u16 {
        by_rank([100.0, 200.0, 400.0, 650.0, 950.0, 1350.0, 1900.0, 2600.0, 3400.0, 4500.0], self.rank()) as u16
    }
}

/// Значение таблицы по силе материала: целая сила — строка таблицы, дробная — между соседними.
pub fn by_rank(table: [f32; 10], rank: f32) -> f32 {
    let r = rank.clamp(0.0, 9.0);
    let i = (r.floor() as usize).min(9);
    let j = (i + 1).min(9);
    table[i] + (table[j] - table[i]) * (r - i as f32)
}

/// Перекрасить стальной пиксель в цвет материала по его яркости.
pub fn recolor(c: [f32; 3], base: [f32; 3]) -> [f32; 3] {
    let l = (c[0] + c[1] + c[2]) / 3.0;
    let (k, w) = if l < 0.72 { (0.35 + l * 0.9, 0.0) } else { (1.0, (l - 0.72) * 1.2) };
    base.map(|v| {
        let v = (v * k).min(1.0);
        v + (1.0 - v) * w.clamp(0.0, 0.6)
    })
}

/// Узор бенитоита (Update 6.2): сетка треугольных кристаллов, каждый с цветовыми слоями, как у настоящего
/// бенитоита на срезе. Возвращает слой (0 — край, 1 — синий, 2 — середина) и горит ли середина.
fn benitoite_zone(u: i32, y: i32) -> (u8, bool) {
    const SIDE: i32 = 14;
    const H: i32 = 12;
    let row = y.div_euclid(H);
    let ty = y.rem_euclid(H) as f32 + 0.5;
    let u = u + row.rem_euclid(2) * SIDE / 2;
    let (col, tu) = (u.div_euclid(SIDE), u.rem_euclid(SIDE) as f32 + 0.5);
    let (side, h) = (SIDE as f32, H as f32);
    // Треугольник остриём вверх стоит в середине клетки, остриём вниз — на её границах.
    let up = (h - ty) / h * side * 0.5 - (tu - side * 0.5).abs();
    let (d, id) = if up > 0.0 {
        (ty.min(up * 0.86), col * 2)
    } else {
        ((h - ty).min(-up * 0.86), col * 2 + if tu > side * 0.5 { 1 } else { -1 })
    };
    let zone = if d < 0.7 { 0 } else if d < 2.2 { 1 } else { 2 };
    (zone, (id * 7 + row * 5).rem_euclid(3) == 0)
}

/// Рисунок лезвия двух высших материалов поверх `recolor` (остальные — просто другой цвет): у бенитоита
/// треугольные кристаллы слоями, у пейнита тлеющие прожилки. `p` — клетка модели или пиксель иконки (z = 0).
/// Каналы больше 1 — настоящее свечение: их подхватывает bloom камеры.
pub fn top_pattern(level: u8, p: bevy::math::IVec3, c: [f32; 3]) -> Option<[f32; 3]> {
    let l = (c[0] + c[1] + c[2]) / 3.0;
    match Material::of(level) {
        Material::Benitoite => {
            // Кромка лезвия светится, как бенитоит под ультрафиолетом.
            if l > 0.93 {
                return Some([0.42, 1.10, 2.10]);
            }
            let k = 0.72 + l * 0.45;
            let (zone, lit) = benitoite_zone(p.x + p.z, p.y);
            Some(match zone {
                // Светлый край кристалла, синий слой, тёмная середина; у части кристаллов она горит.
                0 => [0.26 * k, 0.60 * k, 1.00 * k],
                1 => [0.06 * k, 0.22 * k, 0.84 * k],
                _ if lit => [0.30, 0.95, 2.00],
                _ => [0.04 * k, 0.08 * k, 0.46 * k],
            })
        }
        Material::Painite => {
            // Друза рубиновых инструментов, но тёмная, как остывающая лава: светлые грани раскалены (просьба
            // 2026-12-17: «текстурку рубиновых на пейнитовые, с перекраской»).
            if l > 0.80 {
                Some([2.00, 0.50, 0.10])
            } else {
                Some([0.10 + l * 0.75, 0.03 + l * 0.17, 0.03 + l * 0.05])
            }
        }
        _ => None,
    }
}

/// Сталь: серый холодный пиксель (дерево, кожа, кольца и камни — нет).
pub fn is_steel(c: [f32; 3]) -> bool {
    let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    hi - lo < 0.2 && c[2] >= c[0] && hi > 0.25
}

/// Своё имя предмета. Строки живут до конца программы (их мало), поэтому `Copy`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Label(&'static str);

/// Длина имени в символах.
pub const NAME_MAX: usize = 24;

impl Label {
    /// Обрезает пробелы и длину; пустое — нет имени.
    pub fn new(s: &str) -> Option<Label> {
        static ALL: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
        let clean: String = s.chars().filter(|c| !c.is_control()).take(NAME_MAX).collect();
        // Как в сохранении: слова через один пробел.
        let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
        if clean.is_empty() {
            return None;
        }
        let mut guard = ALL.lock().ok()?;
        let set = guard.get_or_insert_with(HashSet::new);
        if let Some(have) = set.get(clean.as_str()) {
            return Some(Label(have));
        }
        let leaked: &'static str = Box::leak(clean.into_boxed_str());
        set.insert(leaked);
        Some(Label(leaked))
    }

    pub fn as_str(self) -> &'static str {
        self.0
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Mods {
    pub parts: [u8; 3],
    pub name: Option<Label>,
}

impl Mods {
    /// Каким предмет делается на верстаке (молот — сразу железный, остальное деревянное).
    pub fn fresh(item: Item) -> Mods {
        let parts = if item == Item::Hammer { [IRON, 0, 0] } else { [0; 3] };
        Mods { parts, name: None }
    }

    /// Предмет из сохранения до наковальни: инструменты были стальными.
    pub fn legacy(item: Item) -> Mods {
        let parts = if item.upgradable() { [IRON, 0, 0] } else { [0; 3] };
        Mods { parts, name: None }
    }

    /// Строка для сохранения: `m2,0,1 Имя с пробелами`.
    pub fn to_text(self) -> String {
        let [a, b, c] = self.parts;
        let name = self.name.map_or(String::new(), |n| format!(" {}", n.as_str()));
        format!("m{a},{b},{c}{name}")
    }

    /// Обратно: слова строки сохранения после износа. Нет слова `m…` — старое сохранение.
    pub fn from_words(item: Item, words: &[&str]) -> Mods {
        let Some(code) = words.first().and_then(|w| w.strip_prefix('m')) else {
            return Mods::legacy(item);
        };
        let mut m = Mods::default();
        for (p, v) in m.parts.iter_mut().zip(code.split(',')) {
            // У капсулы части — не материалы, а номер записи (`structures::holo`).
            let most = if item == Item::Projector { u8::MAX } else { Material::ALL.len() as u8 - 1 };
            *p = v.parse::<u8>().unwrap_or(0).min(most);
        }
        m.name = Label::new(&words[1..].join(" "));
        m
    }

    fn at(self, part: usize, table: [f32; 10]) -> f32 {
        by_rank(table, Material::of(self.parts[part]).rank())
    }

    // ---------- Инструмент ----------

    /// Во сколько раз сильнее удар (железо — как раньше).
    pub fn damage(self) -> f32 {
        self.at(BLADE, [0.75, 0.88, 1.0, 1.15, 1.3, 1.5, 1.75, 2.0, 2.3, 2.7])
    }

    /// Полная сила удара: лезвие и рукоять. Железо с железной рукоятью — как раньше.
    pub fn power(self) -> f32 {
        self.damage() * self.grip() / SWING
    }

    /// Шанс лишнего предмета с удара.
    pub fn luck(self) -> f32 {
        self.at(BLADE, [0.0, 0.03, 0.06, 0.12, 0.2, 0.3, 0.4, 0.5, 0.6, 0.72])
    }

    /// Особое свойство бенитоита и пейнита: шанс ещё одного предмета сверх удачи.
    pub fn bounty(self) -> f32 {
        match Material::of(self.parts[BLADE]) {
            Material::Benitoite => 0.20,
            Material::Painite => 0.30,
            _ => 0.0,
        }
    }

    /// Особое свойство пейнита: шанс, что удар не потратит прочность.
    pub fn spare(self) -> f32 {
        if Material::of(self.parts[BLADE]) == Material::Painite { 0.25 } else { 0.0 }
    }

    /// Во сколько раз рукоять усиливает удар (до 2026-12-17 она ускоряла взмах: теперь все бьют в одном темпе,
    /// а урон в секунду остался прежним).
    pub fn grip(self) -> f32 {
        self.at(HANDLE, [1.0, 1.05, 1.1, 1.18, 1.27, 1.37, 1.48, 1.6, 1.72, 1.85])
    }

    // ---------- Удочка ----------

    /// Множитель зелёной зоны.
    pub fn zone(self) -> f32 {
        self.at(HOOK, [1.0, 1.15, 1.35, 1.7, 1.78, 1.86, 1.94, 2.02, 2.1, 2.2])
    }

    /// Множитель ожидания поклёвки.
    pub fn wait(self) -> f32 {
        self.at(HOOK, [1.0, 0.9, 0.8, 0.62, 0.58, 0.55, 0.52, 0.49, 0.46, 0.43])
    }

    /// Самая тяжёлая рыба, кг. Выше золота не растёт: тяжелее 150 кг рыбы нет (120 кг × «идеально»).
    pub fn max_kg(self) -> f32 {
        self.at(SHAFT, [15.0, 25.0, 50.0, 160.0, 160.0, 160.0, 160.0, 160.0, 160.0, 160.0])
    }

    pub fn rod_wear(self) -> f32 {
        self.at(SHAFT, [1.0, 1.4, 2.0, 3.0, 3.5, 4.0, 4.6, 5.2, 6.0, 7.0])
    }

    /// Скорость подмотки (Update 6.1, этап 5): ствол выше золота быстрее вытаскивает рыбу.
    pub fn reel(self) -> f32 {
        self.at(SHAFT, [1.0, 1.0, 1.0, 1.0, 1.12, 1.24, 1.36, 1.5, 1.65, 1.8])
    }

    /// Удача на редкую рыбу.
    pub fn rod_luck(self) -> f32 {
        self.at(INSERT, [1.0, 1.1, 1.2, 1.35, 1.5, 1.65, 1.8, 2.0, 2.2, 2.4])
    }

    /// Контроль: множитель скорости маркера.
    pub fn control(self) -> f32 {
        self.at(INSERT, [1.0, 0.97, 0.93, 0.88, 0.84, 0.8, 0.75, 0.7, 0.66, 0.62])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_roundtrip_keeps_parts_and_name() {
        let m = Mods { parts: [3, 1, 9], name: Label::new("  Моя Любимая кирка ") };
        let t = m.to_text();
        let words: Vec<&str> = t.split_whitespace().collect();
        assert_eq!(Mods::from_words(Item::Pickaxe, &words), m);
        assert_eq!(Mods::from_words(Item::Pickaxe, &[]).parts, [IRON, 0, 0]);
        assert_eq!(Mods::from_words(Item::FishingRod, &[]).parts, [0; 3]);
    }

    #[test]
    fn higher_level_is_never_worse() {
        let of = |n| Mods { parts: [n; 3], name: None };
        for n in 0..9u8 {
            let (a, b) = (of(n), of(n + 1));
            assert!(b.damage() > a.damage() && b.luck() > a.luck() && b.grip() > a.grip() && b.power() > a.power());
            assert!(b.zone() >= a.zone() && b.wait() <= a.wait() && b.max_kg() >= a.max_kg() && b.reel() >= a.reel());
            assert!(b.rod_luck() > a.rod_luck() && b.control() < a.control());
        }
    }

    #[test]
    fn only_top_two_blades_have_perks_and_pattern() {
        let of = |m: Material| Mods { parts: [m.level(), 0, 0], name: None };
        for m in Material::BLADES {
            let top = matches!(m, Material::Benitoite | Material::Painite);
            assert_eq!(of(m).bounty() > 0.0, top, "{m:?}");
            let drawn = (0..20).any(|i| top_pattern(m.level(), bevy::math::IVec3::new(0, i, 2 * i), [0.7; 3]).is_some());
            assert_eq!(drawn, top, "{m:?}");
        }
        assert!(of(Material::Painite).bounty() > of(Material::Benitoite).bounty());
        assert!(of(Material::Painite).spare() > 0.0 && of(Material::Benitoite).spare() == 0.0);
    }

    #[test]
    fn maple_and_blackstone_work_as_wood_and_stone() {
        assert_eq!(Material::from_item(Item::MapleWood), Some(Material::Wood));
        assert_eq!(Material::from_item(Item::Blackstone), Some(Material::Stone));
        assert_eq!(Material::from_item(Item::Fiber), None);
    }

    #[test]
    fn durability_grows_with_blade_level() {
        assert_eq!(Material::Wood.wear(), 100);
        assert_eq!(Material::Tanzanite.wear(), 2600);
        for w in Material::BLADES.windows(2) {
            assert!(w[1].wear() > w[0].wear());
        }
    }

    #[test]
    fn snail_shell_is_last_and_between_iron_and_gold() {
        // Номер в сохранении — последний (старые номера не сдвинулись), сила — средняя.
        assert_eq!(Material::ALL.last(), Some(&Material::SnailShell));
        assert_eq!(Material::Painite.level(), 9);
        assert!(Material::Iron.rank() < Material::SnailShell.rank() && Material::SnailShell.rank() < Material::Gold.rank());
        assert!(!Material::SnailShell.blade_ok() && Material::BLADES.iter().all(|m| m.blade_ok()));
        assert_eq!(Material::from_item(Item::SnailShell), Some(Material::SnailShell));
        let with = |m: Material| Mods { parts: [0, m.level(), m.level()], name: None };
        let (iron, shell, gold) = (with(Material::Iron), with(Material::SnailShell), with(Material::Gold));
        assert!(iron.grip() < shell.grip() && shell.grip() < gold.grip());
        assert!(iron.rod_luck() < shell.rod_luck() && shell.rod_luck() < gold.rod_luck());
        assert!(iron.control() > shell.control() && shell.control() > gold.control());
        // Целые уровни считаются как раньше.
        assert_eq!(with(Material::Ruby).grip(), 1.37);
    }

    #[test]
    fn snail_shell_parts_survive_save() {
        let m = Mods { parts: [4, Material::SnailShell.level(), 0], name: None };
        let t = m.to_text();
        assert_eq!(t, "m4,10,0");
        let words: Vec<&str> = t.split_whitespace().collect();
        assert_eq!(Mods::from_words(Item::Axe, &words), m);
        // Старые сохранения: номера 0..=9 читаются как раньше, лишнее обрезается до последнего.
        assert_eq!(Mods::from_words(Item::Axe, &["m9,9,0"]).parts, [9, 9, 0]);
        assert_eq!(Mods::from_words(Item::Axe, &["m2,99,0"]).parts, [2, 10, 0]);
    }

    #[test]
    fn empty_name_is_no_name() {
        assert_eq!(Label::new("   "), None);
        assert_eq!(Label::new(&"я".repeat(99)).map(|l| l.as_str().chars().count()), Some(NAME_MAX));
    }
}
