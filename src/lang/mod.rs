//! Язык интерфейса: русский (исходный, прямо в коде) и английский (`en.txt`).
//!
//! - Ключ перевода — сама русская строка. `tr("Настройки")` → «Settings» на английском,
//!   строки нет в `en.txt` — возвращается русская, ничего не ломается.
//! - Строки с числами и именами переводятся шаблоном: в `en.txt` ключ `Размер пикселя: {}`
//!   подходит и к «Размер пикселя: 2». Вставки `{}` сами ищутся в словаре точным совпадением.
//! - Текущий язык — глобальный (`current`), чтобы `tr` работал из любой функции без ресурсов.
//!   Его ставит `save::Settings` при загрузке и при смене в настройках (`set`).
//! - Любой `Text`/`TextSpan`/`Text2d` с русскими буквами переводится сам (`auto_tr`): целиком,
//!   по шаблону или построчно. Оригинал хранится в `TrSeen`, при смене языка текст переписывается.
//!   Поэтому почти весь перевод — это словарь, код трогать не нужно.
//! - По умолчанию: своя сборка (фича `dev`) — русский, сборка для игроков — английский.
//!
//! Формат `en.txt`: русская строка, на следующей строке `= перевод`; пустые строки и `#` — пропуск.
//! Перевод строки внутри текста — `\n`.

use bevy::prelude::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    Ru,
    En,
}

impl Lang {
    /// Язык, если игрок его ещё не выбирал.
    pub fn default_for_build() -> Self {
        if crate::DEV { Lang::Ru } else { Lang::En }
    }

    pub fn word(self) -> &'static str {
        match self {
            Lang::Ru => "ru",
            Lang::En => "en",
        }
    }

    pub fn from_word(w: &str) -> Option<Self> {
        match w {
            "ru" => Some(Lang::Ru),
            "en" => Some(Lang::En),
            _ => None,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn current() -> Lang {
    if CURRENT.load(Ordering::Relaxed) == 1 { Lang::En } else { Lang::Ru }
}

pub fn set(lang: Lang) {
    CURRENT.store(u8::from(lang == Lang::En), Ordering::Relaxed);
}

/// Словарь: точные строки и шаблоны с `{}`.
struct Dict {
    exact: HashMap<&'static str, String>,
    /// Ключи заглавными буквами (собраны из `exact`).
    caps: HashMap<String, String>,
    /// (куски ключа между `{}`, куски перевода между `{}`), длинные шаблоны первыми.
    templates: Vec<(Vec<&'static str>, Vec<String>)>,
}

/// Файлы словаря: интерфейс, мир и предметы, длинные тексты, контент из assets/config.
static EN: LazyLock<Dict> = LazyLock::new(|| {
    parse(concat!(
        include_str!("en.txt"),
        "\n",
        include_str!("en_world.txt"),
        "\n",
        include_str!("en_texts.txt"),
        "\n",
        include_str!("en_content.txt"),
    ))
});

fn unescape(s: &str) -> String {
    s.replace("\\n", "\n")
}

fn parse(text: &'static str) -> Dict {
    let mut exact = HashMap::new();
    let mut templates = Vec::new();
    let mut key: Option<&'static str> = None;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(v) = line.strip_prefix("= ").or_else(|| (line == "=").then_some("")) {
            let Some(k) = key.take() else { continue };
            let v = unescape(v);
            if k.contains("{}") {
                let parts: Vec<&'static str> = k.split("{}").collect();
                let out: Vec<String> = v.split("{}").map(str::to_string).collect();
                if out.len() == parts.len() {
                    templates.push((parts, out));
                } else {
                    warn!("en.txt: в «{k}» и «{v}» разное число {{}}");
                }
            } else {
                exact.insert(k, v);
            }
        } else if !line.is_empty() && !line.starts_with('#') {
            key = Some(line);
        }
    }
    // Те же строки ЗАГЛАВНЫМИ: терминалы и таблица пишут ими.
    let upper: Vec<(&'static str, String)> = exact.iter().map(|(k, v)| (*k, v.to_uppercase())).collect();
    let mut caps = HashMap::new();
    for (k, v) in upper {
        let ku = k.to_uppercase();
        if ku != k && !exact.contains_key(ku.as_str()) {
            caps.insert(ku, v);
        }
    }
    templates.sort_by_key(|(p, _)| std::cmp::Reverse(p.iter().map(|s| s.len()).sum::<usize>()));
    Dict { exact, caps, templates }
}

/// Ключи в файле записаны с `\n`, а в коде — настоящий перевод строки.
fn key_of(s: &str) -> std::borrow::Cow<'_, str> {
    if s.contains('\n') { s.replace('\n', "\\n").into() } else { s.into() }
}

/// Вставки шаблона: `s` разбивается по кускам `parts`, None — не подходит.
fn captures<'a>(parts: &[&str], s: &'a str) -> Option<Vec<&'a str>> {
    let first = parts[0];
    let last = parts[parts.len() - 1];
    if s.len() < first.len() + last.len() || !s.starts_with(first) || !s.ends_with(last) {
        return None;
    }
    let mut rest = &s[first.len()..s.len() - last.len()];
    let mut caps = Vec::with_capacity(parts.len() - 1);
    for mid in &parts[1..parts.len() - 1] {
        let at = rest.find(mid)?;
        caps.push(&rest[..at]);
        rest = &rest[at + mid.len()..];
    }
    caps.push(rest);
    Some(caps)
}

fn exact(d: &Dict, k: &str) -> Option<String> {
    d.exact.get(k).or_else(|| d.caps.get(k)).cloned()
}

fn lookup(d: &Dict, s: &str) -> Option<String> {
    lookup_depth(d, s, 2)
}

fn lookup_depth(d: &Dict, s: &str, depth: u8) -> Option<String> {
    let k = key_of(s);
    if let Some(v) = exact(d, &k) {
        return Some(v);
    }
    if depth == 0 {
        return None;
    }
    let multiline = k.contains("\\n");
    for (parts, out) in &d.templates {
        // Однострочный шаблон не должен проглатывать несколько строк: их переводит построчный ход.
        if multiline && !parts.iter().any(|p| p.contains("\\n")) {
            continue;
        }
        if let Some(caps) = captures(parts, &k) {
            let mut r = out[0].clone();
            for (c, piece) in caps.iter().zip(&out[1..]) {
                let c = unescape(c);
                match lookup_depth(d, &c, depth - 1) {
                    Some(t) => r.push_str(&t),
                    None => r.push_str(&phrases(d, &c)),
                }
                r.push_str(piece);
            }
            return Some(r);
        }
    }
    None
}

/// Одна строка: целиком; без отступа и номера «( 7)»; по кускам « · »; по словам.
fn line_tr(d: &Dict, l: &str) -> String {
    if !l.chars().any(|c| matches!(c, 'А'..='я' | 'Ё' | 'ё')) {
        return l.to_string();
    }
    if let Some(v) = lookup(d, l) {
        return v;
    }
    let body = l.trim_start();
    let mut cut = l.len() - body.len();
    if body.starts_with('(') {
        if let Some(end) = body.find(") ") {
            if body[1..end].trim().chars().all(|c| c.is_ascii_digit()) {
                cut += end + 2;
            }
        }
    }
    if cut > 0 && cut < l.len() {
        return format!("{}{}", &l[..cut], line_tr(d, &l[cut..]));
    }
    if l.contains(" · ") {
        return l.split(" · ").map(|p| line_tr(d, p)).collect::<Vec<_>>().join(" · ");
    }
    phrases(d, l)
}

/// Запасной ход для составных строк («Древесина 64/12, Камень 40/3»): куски текста между
/// цифрами и знаками препинания ищутся в словаре по отдельности.
fn phrases(d: &Dict, s: &str) -> String {
    if !s.chars().any(|c| matches!(c, 'А'..='я' | 'Ё' | 'ё')) {
        return s.to_string();
    }
    let word = |c: char| matches!(c, 'А'..='я' | 'Ё' | 'ё' | ' ' | '-');
    let mut out = String::with_capacity(s.len());
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        let t = run.trim();
        if t.is_empty() {
            out.push_str(run);
        } else {
            let lead = &run[..run.len() - run.trim_start().len()];
            let tail = &run[run.trim_end().len()..];
            out.push_str(lead);
            out.push_str(&exact(d, t).unwrap_or_else(|| t.to_string()));
            out.push_str(tail);
        }
        run.clear();
    };
    for c in s.chars() {
        if word(c) {
            run.push(c);
        } else {
            flush(&mut run, &mut out);
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    out
}

/// Перевод строки на текущий язык. Нет перевода — сама строка.
pub fn tr(s: &str) -> String {
    if current() == Lang::Ru || s.is_empty() {
        return s.to_string();
    }
    screen_tr(s)
}

/// Английский текст независимо от выбранного языка.
#[cfg(test)]
pub fn translate_for_test(s: &str) -> String {
    screen_tr(s)
}

/// Есть ли английский перевод (для проверки непереведённого).
#[allow(dead_code)]
pub fn has_en(s: &str) -> bool {
    lookup(&EN, s).is_some()
}

/// Оригинал переведённого текста на экране: чтобы вернуть его при смене языка
/// и не переводить свой же перевод повторно.
#[derive(Component)]
pub struct TrSeen {
    src: String,
    out: String,
}

/// Текст не переводится никогда: ники игроков («Кот» не должен стать «Cat»).
#[derive(Component)]
pub struct Verbatim;

/// Текстовые компоненты, которые переводятся сами.
pub trait TextLike: Component<Mutability = bevy::ecs::component::Mutable> {
    fn get(&self) -> &str;
    fn put(&mut self, s: String);
}

macro_rules! text_like {
    ($t:ty) => {
        impl TextLike for $t {
            fn get(&self) -> &str {
                &self.0
            }
            fn put(&mut self, s: String) {
                self.0 = s;
            }
        }
    };
}
text_like!(Text);
text_like!(TextSpan);
text_like!(Text2d);

fn cyrillic(s: &str) -> bool {
    s.chars().any(|c| matches!(c, 'А'..='я' | 'Ё' | 'ё'))
}

/// Кэш переводов строк, которые меняются каждый кадр (таймеры, счётчики).
static CACHE: LazyLock<std::sync::Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

/// Перевод текста на экране: целиком, иначе по строкам. Для английского.
fn screen_tr(s: &str) -> String {
    if let Ok(c) = CACHE.lock() {
        if let Some(v) = c.get(s) {
            return v.clone();
        }
    }
    let out = match lookup(&EN, s) {
        Some(v) => v,
        None => s.split('\n').map(|l| line_tr(&EN, l)).collect::<Vec<_>>().join("\n"),
    };
    if let Ok(mut c) = CACHE.lock() {
        if c.len() > 4096 {
            c.clear();
        }
        c.insert(s.to_string(), out.clone());
    }
    out
}

pub struct LangPlugin;

impl Plugin for LangPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            (auto_tr::<Text>, auto_tr::<TextSpan>, auto_tr::<Text2d>).before(bevy::ui::UiSystems::Prepare).before(bevy::text::Text2dUpdateSystems),
        );
    }
}

/// Любой текст с русскими буквами переводится, как только появляется или меняется.
/// При смене языка все запомненные тексты переписываются заново.
fn auto_tr<C: TextLike>(mut commands: Commands, mut last: Local<Option<Lang>>, mut q: Query<(Entity, &mut C, Option<&mut TrSeen>), Without<Verbatim>>) {
    let now = current();
    let switched = last.is_some_and(|l| l != now);
    *last = Some(now);
    for (e, mut t, m) in &mut q {
        if switched {
            if let Some(mut m) = m {
                let out = if now == Lang::En { screen_tr(&m.src) } else { m.src.clone() };
                if t.get() != out {
                    t.put(out.clone());
                }
                m.out = out;
                continue;
            }
        }
        if !t.is_changed() {
            continue;
        }
        if let Some(m) = &m {
            if t.get() == m.out {
                continue;
            }
        }
        if m.is_none() && !cyrillic(t.get()) {
            continue;
        }
        let src = t.get().to_string();
        let out = if now == Lang::En { screen_tr(&src) } else { src.clone() };
        if out != src {
            t.put(out.clone());
        }
        match m {
            Some(mut m) => {
                m.src = src;
                m.out = out;
            }
            None => {
                commands.entity(e).insert(TrSeen { src, out });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lang_templates_and_fallback() {
        let d = parse("Настройки\n= Settings\n\nРазмер пикселя: {}\n= Pixel size: {}\n\nВкл\n= On\n\nА {} и {} б\n= A {} and {} b\n\nДве\\nстроки\n= Two\\nlines\n");
        assert_eq!(lookup(&d, "Настройки").as_deref(), Some("Settings"));
        assert_eq!(lookup(&d, "Размер пикселя: 3").as_deref(), Some("Pixel size: 3"));
        assert_eq!(lookup(&d, "А Вкл и 5 б").as_deref(), Some("A On and 5 b"));
        assert_eq!(lookup(&d, "Две\nстроки").as_deref(), Some("Two\nlines"));
        assert_eq!(lookup(&d, "Нет такого"), None);
        assert_eq!(lookup(&d, "НАСТРОЙКИ").as_deref(), Some("SETTINGS"));
        assert_eq!(phrases(&d, "Настройки 64/12, Вкл 3"), "Settings 64/12, On 3");
        assert_eq!(line_tr(&d, "( 7) Настройки · Вкл"), "( 7) Settings · On");
        assert_eq!(line_tr(&d, "  Размер пикселя: 4"), "  Pixel size: 4");
    }

    #[test]
    fn lang_file_parses() {
        let d = &*EN;
        assert_eq!(lookup(d, "Играть").as_deref(), Some("Play"));
        assert_eq!(lookup(d, "Размер пикселя: 2").as_deref(), Some("Pixel size: 2"));
        for (parts, _) in &d.templates {
            assert!(parts.len() >= 2);
        }
    }

    /// Строки Update 6.2: саженцы и капсула голограммы.
    #[test]
    fn lang_update_6_2_lines() {
        for ru in [
            "Росток клёна, стадия 1 из 4, 12 %, осталось 25 мин · E — выкопать",
            "Молодая пальма, стадия 3 из 4, 90 %, осталось меньше минуты · E — выкопать",
            "Капсулу снимает кирка",
            "[E] Коснуться линзы",
            "Капсула с голограммой",
            "Не поддаётся. Нужна рубиновая кирка или лучше",
            "Царь-Древо",
            crate::inventory::Item::Projector.name(),
            crate::inventory::Item::SeaHeart.name(),
            crate::inventory::Item::SeaEye.name(),
        ] {
            let out = screen_tr(ru);
            assert!(!out.contains(|c: char| matches!(c, 'А'..='я' | 'ё' | 'Ё')), "{ru} → {out}");
        }
        // Все предметы называются и по-английски.
        for i in crate::inventory::Item::all() {
            let out = screen_tr(i.name());
            assert!(!out.contains(|c: char| matches!(c, 'А'..='я')), "{} → {out}", i.name());
        }
    }

    /// Строки Update 6.1 (этап 6): наковальня с особым свойством и подмоткой, саженцы, награды рыб.
    #[test]
    fn lang_update_6_1_lines() {
        let cases = [
            ("Лезвие: Пейнит (удар x1.90, удача 30%)\nРукоять: Железо (сила +10%)\nОсобое: 30% шанс лишней добычи, 25% ударов не тупят",
             "Blade:"),
            ("Крюк: Пирит (зона +40%, клюёт на 20% быстрее)\nСтвол: Рубин (до 30 кг, подмотка +20%)\nВставки: Железо (удача +5%, контроль +5%)",
             "Shaft:"),
            ("Удар x1.50 → x1.70, удача 10% → 15%, прочность 300 → 400\nОсобое: 20% шанс лишней добычи", "durability"),
            ("Подмотка +20% → +40%, прочность 300 → 400", "Reel"),
            ("Слишком близко к другому дереву", "Too close"),
            ("Бестиарий рыб 50%: награда — Жемчуг ×1", "Fish bestiary 50%"),
        ];
        for (ru, en) in cases {
            let out = screen_tr(ru);
            assert!(out.contains(en), "{ru} → {out}");
            for l in out.lines() {
                assert!(!l.starts_with(|c: char| matches!(c, 'А'..='я')), "{ru} → {out}");
            }
        }
    }
}
