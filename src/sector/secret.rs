//! Секреты финала (Prerelease Update Part 2, этап 6, просьба 2026-12-10):
//! - клик по надписи DREAMORE в финальной сцене — секретная страница КПК: личный журнал Освальда
//!   с сюжетом TWILIGHT (DESIGN §14–15). Закрывается кликом, Esc или E, финал идёт дальше;
//! - Y на вопросе CONTINUE? — неофициальное сообщение Бретта и мини-обзор мира игрока (время,
//!   минералы, рыбы, Таблица Ларбадора, постройки и станции). Любая клавиша — дальше наблюдателем.
//! Текст печатается по буквам, как в КПК. Тексты — `STORY` и `review_text` ниже.
//! Снимки: `DREAMORE_SECRET=story|review` открывает страницу сразу при входе в мир.

use super::ending::{EndWord, Ending, TITLE_IN};
use crate::style::Fonts;
use bevy::prelude::*;
use std::collections::HashMap;

/// Букв в секунду при печати.
const TYPE_RATE: f32 = 90.0;
/// Раньше этого после открытия страница не закрывается (чтобы не закрыть тем же нажатием).
const MIN_OPEN: f32 = 0.5;

const GREEN: Color = Color::srgb(41.0 / 255.0, 204.0 / 255.0, 82.0 / 255.0);
const BLACK: Color = Color::srgb(5.0 / 255.0, 8.0 / 255.0, 5.0 / 255.0);
const BEIGE: Color = Color::srgb_u8(0xd9, 0xcb, 0xa3);
const BEIGE_DARK: Color = Color::srgb_u8(0x8f, 0x7f, 0x5a);
const INK: Color = Color::srgb_u8(0x3b, 0x31, 0x22);

/// Секретная страница КПК (сюжет).
pub const STORY: &str = "\
Если ты это читаешь, player_1, значит Бретт опять забыл закрыть порт.

TWILIGHT строили не ради минералов. Таблица Ларбадора — ключ к отчёту ORION-9, а не к выходу.

Час снаружи — шесть с половиной дней здесь. Ты пробыл в симуляции дольше, чем думаешь.

player_0 почти закончил таблицу. Его профиль до сих пор ходит по кругу в секторе 7. Velora решила, что так полезнее.

Кевин — не наша идея. Маролодис ошибся в одной строке, и под Дюнами завелось то, что нельзя удалить, не удалив всё остальное.

После эксперимента TWILIGHT сотрут. Я просил отсрочку. Мне ответили: «данные важнее тестера».

Я не знаю, где ты сейчас. Статус: UNKNOWN. Но если ты ещё здесь —
не верь, что заполненная таблица = выход.

— О.";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Story,
    Review,
}

#[derive(Resource, Default)]
pub struct Secret {
    page: Option<Page>,
    /// Секунды с открытия.
    t: f32,
    /// Готовый текст обзора (собран в момент открытия).
    review: String,
}

impl Secret {
    pub fn open(&self) -> bool {
        self.page.is_some()
    }

    /// Y на вопросе финала: сообщение Бретта и обзор мира.
    pub fn show_review(&mut self) {
        self.page = Some(Page::Review);
        self.t = 0.0;
    }
}

/// Что попадает в обзор мира.
#[derive(Default, Debug, Clone)]
pub struct Review {
    pub world: String,
    /// Настоящие секунды в мире.
    pub playtime: f32,
    pub minerals: (usize, usize),
    pub fish: (usize, usize),
    pub larbador: (usize, usize),
    /// Блоки построек: всего и самые частые (название, сколько).
    pub blocks: usize,
    pub top: Vec<(&'static str, usize)>,
    /// Поставленные станции и вещи: (название, сколько).
    pub stations: Vec<(&'static str, usize)>,
}

/// Время снаружи и внутри TWILIGHT (1 час снаружи ≈ 6,5 дня внутри, DESIGN §14.3).
fn times(secs: f32) -> (String, String) {
    let mins = (secs / 60.0).round() as u32;
    let outside = if mins >= 60 { format!("{} ч {} мин", mins / 60, mins % 60) } else { format!("{mins} мин") };
    let days = secs / 3600.0 * 6.5;
    let inside = if days >= 1.0 { format!("≈ {:.0} дн.", days) } else { format!("≈ {:.0} ч", days * 24.0) };
    (outside, inside)
}

/// Текст сообщения Бретта с обзором мира.
pub fn review_text(r: &Review) -> String {
    let (outside, inside) = times(r.playtime);
    let mut s = String::new();
    s.push_str(">> ВХОДЯЩЕЕ: БРЕТТ (неофициально)\n\n");
    s.push_str("Эй, player_1! Освальд говорит, что ты всё равно ничего не изменишь.\n");
    s.push_str("А я говорю: посмотри, сколько ты тут наворотил.\n\n");
    s.push_str(&format!("МИР ........ {}\n", if r.world.is_empty() { "без имени" } else { &r.world }));
    s.push_str(&format!("ВРЕМЯ ...... снаружи {outside}, в TWILIGHT {inside}\n"));
    s.push_str(&format!("МИНЕРАЛЫ ... {} из {}\n", r.minerals.0, r.minerals.1));
    s.push_str(&format!("РЫБЫ ....... {} из {}\n", r.fish.0, r.fish.1));
    s.push_str(&format!("ЛАРБАДОР ... {} из {} клеток\n", r.larbador.0, r.larbador.1));
    if r.blocks == 0 {
        s.push_str("ПОСТРОЙКИ .. ни одного блока. Жил в беседке? Уважаю.\n");
    } else {
        let top: Vec<String> = r.top.iter().map(|(n, k)| format!("{n} ×{k}")).collect();
        s.push_str(&format!("ПОСТРОЙКИ .. {} блоков: {}\n", r.blocks, top.join(", ")));
    }
    if !r.stations.is_empty() {
        let list: Vec<String> = r.stations.iter().map(|(n, k)| if *k > 1 { format!("{n} ×{k}") } else { (*n).to_string() }).collect();
        s.push_str(&format!("СТАНЦИИ .... {}\n", list.join(", ")));
    }
    s.push_str("\nМир никуда не денется, пока его не сотрут. Гуляй. Камеры я выключу.\n\n");
    s.push_str("[ любая клавиша — продолжить ]");
    s
}

/// Самые частые по счёту, не больше `n`, при равенстве — по названию.
fn top_counts(counts: HashMap<&'static str, usize>, n: usize) -> Vec<(&'static str, usize)> {
    let mut v: Vec<_> = counts.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    v.truncate(n);
    v
}

#[derive(Component)]
pub(super) struct SecretRoot(Page);
#[derive(Component)]
pub(super) struct SecretText(Page);

/// Один раз, когда шрифты готовы.
pub(super) fn spawn(mut commands: Commands, fonts: Option<Res<Fonts>>, mut done: Local<bool>) {
    // Шрифт терминала смерти без кириллицы: везде обычный.
    let (false, Some(fonts)) = (*done, fonts) else { return };
    *done = true;
    let full = || Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, display: Display::None, ..default() };
    // Страница КПК: бежевый корпус, чёрно-зелёный экран.
    commands
        .spawn((SecretRoot(Page::Story), full(), BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.7)), GlobalZIndex(950), Pickable::IGNORE))
        .with_children(|r| {
            r.spawn((
                Node { width: Val::Vw(56.0), padding: UiRect::all(Val::Px(18.0)), flex_direction: FlexDirection::Column, row_gap: Val::Px(10.0), border: UiRect::all(Val::Px(4.0)), border_radius: BorderRadius::all(Val::Px(14.0)), ..default() },
                BackgroundColor(BEIGE),
                BorderColor::all(BEIGE_DARK),
            ))
            .with_children(|c| {
                c.spawn((Text::new("КПК  //  ORION-9  //  ЛИЧНЫЙ ЖУРНАЛ: ОСВАЛЬД  //  ДОСТУП ЗАКРЫТ"), TextFont { font: fonts.body.clone().into(), font_size: 15.0.into(), ..default() }, TextColor(INK)));
                c.spawn((
                    Node { padding: UiRect::all(Val::Px(22.0)), border: UiRect::all(Val::Px(2.0)), border_radius: BorderRadius::all(Val::Px(6.0)), min_height: Val::Vh(46.0), ..default() },
                    BackgroundColor(BLACK),
                    BorderColor::all(Color::srgb_u8(0x3a, 0x35, 0x28)),
                ))
                .with_children(|s| {
                    s.spawn((SecretText(Page::Story), Text::new(""), TextFont { font: fonts.body.clone().into(), font_size: 19.0.into(), ..default() }, TextColor(GREEN)));
                });
                c.spawn((Text::new("[ЛКМ / Esc / E] — закрыть"), TextFont { font: fonts.body.clone().into(), font_size: 14.0.into(), ..default() }, TextColor(INK)));
            });
        });
    // Сообщение Бретта: терминал на весь экран.
    commands
        .spawn((SecretRoot(Page::Review), full(), BackgroundColor(BLACK), GlobalZIndex(950), Pickable::IGNORE))
        .with_children(|r| {
            r.spawn((Node { width: Val::Vw(70.0), ..default() },)).with_children(|c| {
                c.spawn((SecretText(Page::Review), Text::new(""), TextFont { font: fonts.body.clone().into(), font_size: 20.0.into(), ..default() }, TextColor(GREEN)));
            });
        });
}

/// Клик по DREAMORE в финальной сцене открывает страницу; нажатие закрывает.
#[allow(clippy::type_complexity)]
pub(super) fn input(
    time: Res<Time>,
    end: Res<Ending>,
    mut s: ResMut<Secret>,
    word: Query<&Interaction, (Changed<Interaction>, With<EndWord>)>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    screen: Res<crate::menu::Screen>,
    mut forced: Local<bool>,
) {
    // Для снимков: DREAMORE_SECRET=story|review — открыть сразу в мире, напечатанной целиком.
    if !*forced && *screen == crate::menu::Screen::Playing {
        *forced = true;
        let page = match std::env::var("DREAMORE_SECRET").as_deref() {
            Ok("story") => Some(Page::Story),
            Ok("review") => Some(Page::Review),
            _ => None,
        };
        if page.is_some() {
            s.page = page;
            s.t = 1000.0;
        }
    }
    match s.page {
        None => {
            let shown = end.t.is_some_and(|t| t >= TITLE_IN);
            if shown && word.iter().any(|i| *i == Interaction::Pressed) {
                s.page = Some(Page::Story);
                s.t = 0.0;
                mouse.clear_just_pressed(MouseButton::Left);
            }
        }
        Some(page) => {
            s.t += time.delta_secs();
            let close = match page {
                Page::Story => keys.any_just_pressed([KeyCode::Escape, KeyCode::KeyE]) || mouse.just_pressed(MouseButton::Left),
                Page::Review => keys.get_just_pressed().next().is_some() || mouse.get_just_pressed().next().is_some(),
            };
            if close && s.t > MIN_OPEN {
                // Сначала допечатать, потом закрыть.
                if s.t * TYPE_RATE < text_len(&s, page) as f32 {
                    s.t = text_len(&s, page) as f32 / TYPE_RATE + MIN_OPEN;
                } else {
                    s.page = None;
                }
                keys.reset_all();
                mouse.reset_all();
            }
        }
    }
}

fn text_len(s: &Secret, page: Page) -> usize {
    match page {
        Page::Story => crate::lang::tr(STORY).chars().count(),
        Page::Review => crate::lang::tr(&s.review).chars().count(),
    }
}

/// Собирает обзор мира в момент открытия.
#[allow(clippy::too_many_arguments)]
pub(super) fn collect(
    mut s: ResMut<Secret>,
    mut was: Local<Option<Page>>,
    slot: Res<crate::save::Slot>,
    found: Res<crate::books::Discovered>,
    table: Res<crate::larbador::Larbador>,
    placed: Query<&crate::craft::Placed>,
) {
    let now = s.page;
    if now == Some(Page::Review) && *was != now {
        let mut blocks: HashMap<&'static str, usize> = HashMap::new();
        let mut total = 0;
        crate::building::grid::with(|g| {
            for (_, part) in g.models() {
                total += 1;
                *blocks.entry(part.block.base().name()).or_default() += 1;
            }
        });
        let mut st: HashMap<&'static str, usize> = HashMap::new();
        for p in &placed {
            *st.entry(p.item.name()).or_default() += 1;
        }
        let r = Review {
            world: slot.0.as_ref().map(|m| m.name.clone()).unwrap_or_default(),
            playtime: slot.0.as_ref().map_or(0.0, |m| m.playtime),
            minerals: (found.minerals(), crate::camp::ore::Mineral::ALL.len()),
            fish: (found.fish(), crate::fishing::species::Species::ALL.len()),
            larbador: (table.filled(), crate::larbador::CELLS as usize),
            blocks: total,
            top: top_counts(blocks, 3),
            stations: top_counts(st, 6),
        };
        s.review = review_text(&r);
    }
    *was = now;
}

/// Показ и печать по буквам.
pub(super) fn draw(s: Res<Secret>, mut roots: Query<(&SecretRoot, &mut Node)>, mut texts: Query<(&SecretText, &mut Text)>) {
    for (r, mut n) in &mut roots {
        let d = if s.page == Some(r.0) { Display::Flex } else { Display::None };
        if n.display != d {
            n.display = d;
        }
    }
    let Some(page) = s.page else { return };
    let n = (s.t * TYPE_RATE) as usize;
    let full = crate::lang::tr(match page {
        Page::Story => STORY,
        Page::Review => s.review.as_str(),
    });
    for (t, mut txt) in &mut texts {
        if t.0 == page {
            let shown: String = full.chars().take(n).collect();
            if txt.0 != shown {
                txt.0 = shown;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_lists_world_time_and_builds() {
        let r = Review {
            world: "Мой мир".into(),
            playtime: 2.0 * 3600.0,
            minerals: (40, 52),
            fish: (3, 12),
            larbador: (24, 24),
            blocks: 150,
            top: vec![("Доски", 90), ("Камень", 60)],
            stations: vec![("Верстак", 1), ("Сундук", 3)],
        };
        let t = review_text(&r);
        assert!(t.contains("Мой мир"));
        assert!(t.contains("снаружи 2 ч 0 мин, в TWILIGHT ≈ 13 дн."), "{t}");
        assert!(t.contains("150 блоков: Доски ×90, Камень ×60"));
        assert!(t.contains("Верстак, Сундук ×3"));
        assert!(review_text(&Review::default()).contains("ни одного блока"));
    }

    #[test]
    fn top_counts_sorts_and_cuts() {
        let m: HashMap<&'static str, usize> = [("б", 2), ("а", 2), ("в", 5), ("г", 1)].into_iter().collect();
        assert_eq!(top_counts(m, 3), vec![("в", 5), ("а", 2), ("б", 2)]);
    }
}
