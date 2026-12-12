//! Выгрузка данных для сайта-справочника (`wiki/`): минералы и места прямо из таблиц игры.
//! Запуск: `cargo test export_wiki -- --ignored` (это делает `scripts/wiki.ps1`).
//! Картинки сайт берёт сам из атласа иконок игры (`assets/textures/icons_atlas.*`).

use std::fmt::Write as _;

use crate::camp::ore::Mineral;
use crate::inventory::Item;

/// Место, где встречаются минералы.
struct Place {
    id: &'static str,
    name: &'static str,
    biome: &'static str,
    about: &'static str,
    /// Минерал и шанс (доля 0..1) того, что выступ или находка окажется им.
    minerals: Vec<(Mineral, f32)>,
}

/// Распределение старой рулетки шахты на этаже (через `pick_at`, мелким шагом).
fn mine_floor(floor: usize) -> Vec<(Mineral, f32)> {
    const N: usize = 100_000;
    let mut count = vec![0usize; Mineral::MINE.len()];
    for i in 0..N {
        let m = Mineral::pick_at((i as f32 + 0.5) / N as f32, floor);
        if let Some(k) = Mineral::MINE.iter().position(|x| *x == m) {
            count[k] += 1;
        }
    }
    Mineral::MINE.iter().zip(count).map(|(m, c)| (*m, c as f32 / N as f32)).collect()
}

fn places() -> Vec<Place> {
    use crate::underwater::data::{RARE, RARE_CHANCE};
    let mut sulfur = vec![(Mineral::Sulfur, 0.55), (Mineral::Peridot, 0.25)];
    sulfur.extend(mine_floor(1).into_iter().map(|(m, p)| (m, p * 0.20)));
    let rare_total: f32 = RARE.iter().map(|l| l.weight).sum();
    let wrecks = RARE
        .iter()
        .filter_map(|l| match l.item {
            Item::Ore(m) => Some((m, RARE_CHANCE * l.weight / rare_total)),
            _ => None,
        })
        .collect();
    vec![
        Place {
            id: "surface",
            name: "Выходы руды",
            biome: "Поверхность",
            about: "Серые каменные глыбы с цветными вкраплениями прямо на суше острова. Разбиваются киркой, из них выпадают самородки.",
            minerals: mine_floor(0),
        },
        Place {
            id: "mine1",
            name: "Шахта: 1 этаж",
            biome: "Шахта",
            about: "Ходы с деревянной крепью и факелами под лагерем. Руда торчит из стен между рамами и в залах. Чем глубже этаж, тем больше редких камней.",
            minerals: mine_floor(0),
        },
        Place {
            id: "mine2",
            name: "Шахта: 2 этаж",
            biome: "Шахта",
            about: "Второй этаж шахты: угля меньше, редкие камни встречаются чаще.",
            minerals: mine_floor(1),
        },
        Place {
            id: "mine3",
            name: "Шахта: 3 этаж",
            biome: "Шахта",
            about: "Самый глубокий этаж: здесь чаще всего попадаются рубины, изумруды и танзанит.",
            minerals: mine_floor(2),
        },
        Place {
            id: "sulfur",
            name: "Серные Пещеры",
            biome: "Шахта",
            about: "Жёлтые пещеры в шахте с ручьями светящегося серного пара. Пар отнимает здоровье и укачивает, долго в нём не стоять.",
            minerals: sulfur,
        },
        Place {
            id: "seacave",
            name: "Подводные туннели",
            biome: "Подводные туннели",
            about: "Затопленные ходы под дном моря, вход через круглые провалы в дне. Светятся грибы и кораллы, в тупиках есть воздушные карманы. Минералы растут в выступах из песчаника на стенах и полу. В большом зале живёт рыба-таран.",
            minerals: crate::seacave::ores::MINERALS.to_vec(),
        },
        Place {
            id: "amber",
            name: "Янтарный Лес",
            biome: "Янтарный Лес",
            about: "Лес с рыжими деревьями. Капли янтаря прячутся в траве: подойти и подобрать.",
            minerals: vec![(Mineral::Amber, 1.0)],
        },
        Place {
            id: "wrecks",
            name: "Обломки ORION-9",
            biome: "Дно моря",
            about: "Место крушения на дне. В ящиках обычная добыча, а иногда редкая находка, среди которой бывают самоцветы. Шанс указан на один ящик.",
            minerals: wrecks,
        },
    ]
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => write!(o, "\\u{:04x}", c as u32).unwrap(),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn hex(c: [f32; 3]) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("\"#{:02x}{:02x}{:02x}\"", b(c[0]), b(c[1]), b(c[2]))
}

/// Группа минерала по месту в `Mineral::ALL`.
fn group(k: usize) -> &'static str {
    match k {
        0..10 => "Руды шахты",
        10..22 => "Редкие минералы",
        22..50 => "Кристаллы витрины",
        _ => "Особые",
    }
}

pub fn json() -> String {
    let places = places();
    let mut o = String::from("{\n  \"places\": [\n");
    for (i, p) in places.iter().enumerate() {
        let list: Vec<String> = p.minerals.iter().map(|(m, c)| format!("[{}, {:.4}]", esc(m.id()), c)).collect();
        writeln!(
            o,
            "    {{\"id\": {}, \"name\": {}, \"biome\": {}, \"about\": {}, \"minerals\": [{}]}}{}",
            esc(p.id),
            esc(p.name),
            esc(p.biome),
            esc(p.about),
            list.join(", "),
            if i + 1 < places.len() { "," } else { "" }
        )
        .unwrap();
    }
    o.push_str("  ],\n  \"minerals\": [\n");
    for (k, m) in Mineral::ALL.into_iter().enumerate() {
        let price = m.price_range().map_or("null".to_string(), |(a, b)| format!("[{a}, {b}]"));
        writeln!(
            o,
            "    {{\"id\": {}, \"name\": {}, \"group\": {}, \"rarity\": {}, \"price\": {}, \"color\": {}, \"glow\": {}, \"about\": {}}}{}",
            esc(m.id()),
            esc(m.name()),
            esc(group(k)),
            m.rarity(),
            price,
            hex(m.color()),
            hex(m.glow()),
            esc(m.description()),
            if k + 1 < Mineral::ALL.len() { "," } else { "" }
        )
        .unwrap();
    }
    o.push_str("  ],\n");
    fish_json(&mut o);
    o.push_str("}\n");
    o
}

/// Base64 без зависимостей (иконки рыб для сайта).
fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(data.len() * 4 / 3 + 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                o.push(T[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                o.push('=');
            }
        }
    }
    o
}

/// Иконка предмета: [ширина, высота, RGBA в base64] (игра рисует их кодом, в атласе их нет).
fn icon_json(item: Item) -> String {
    let img = crate::inventory::icons::icon(item);
    let (w, h) = (img.width(), img.height());
    format!("[{w}, {h}, \"{}\"]", b64(img.data.as_deref().unwrap_or(&[])))
}

/// Рыбы по биомам: категории бестиария (`species::Home`).
fn fish_json(o: &mut String) {
    use crate::fishing::species::{Home, Species};
    o.push_str("  \"homes\": [");
    let homes: Vec<String> = Home::ALL.into_iter().map(|h| format!("{{\"id\": {}, \"name\": {}}}", esc(h.id()), esc(h.name()))).collect();
    o.push_str(&homes.join(", "));
    o.push_str("],\n  \"fish\": [\n");
    let n = Species::ALL.len();
    for (k, s) in Species::ALL.into_iter().enumerate() {
        let i = s.info();
        let how = if s.amber() {
            "удочкой в прудах и речках"
        } else if s.bottom() {
            "руками на дне (E)"
        } else if i.night {
            "удочкой, только ночью"
        } else {
            "удочкой"
        };
        writeln!(
            o,
            "    {{\"id\": {}, \"name\": {}, \"home\": {}, \"rarity\": {}, \"rarity_name\": {}, \"mass\": [{}, {}], \"purpose\": {}, \"depth\": {}, \"how\": {}, \"length\": {}, \"cooked\": {}, \"hunger\": {}, \"icon\": {}, \"cooked_icon\": {}}}{}",
            esc(i.id),
            esc(i.name),
            esc(s.home().id()),
            i.rarity as u8 + 1,
            esc(i.rarity.name()),
            i.mass.0,
            i.mass.1,
            esc(i.purpose.name()),
            if s.amber() { 0.0 } else { i.depth },
            esc(how),
            i.length,
            esc(s.cooked_name()),
            s.cooked_hunger(),
            icon_json(Item::Fish(s)),
            icon_json(Item::Cooked(s)),
            if k + 1 < n { "," } else { "" }
        )
        .unwrap();
    }
    o.push_str("  ]\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn export_wiki() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("wiki").join("data");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("minerals.json"), json()).unwrap();
    }

    #[test]
    fn wiki_places_add_up() {
        for p in places() {
            let sum: f32 = p.minerals.iter().map(|(_, c)| c).sum();
            assert!(sum <= 1.001, "{}: сумма шансов {sum}", p.id);
            assert!(!p.minerals.is_empty(), "{}: пусто", p.id);
        }
        assert!(json().contains("\"seacave\""));
    }
}
