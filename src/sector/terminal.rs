//! Окно терминала сектора: та же рамка, что у Облучателя и торгового автомата (бежевый
//! корпус, чёрный экран, зелёный текст), открывается поверх инвентаря через `Books::terminal`.
//!
//! Тексты — от пользователя (2026-12-05): терминалы 01–06 в секторе, 07 (новости) на складе
//! главного корпуса. Строка — строка экрана, пустая — отступ. Длинный текст листается колесом.

use super::SectorState;
use crate::books::Books;
use crate::inventory::InventoryUi;
use crate::inventory::ui::PanelRoot;
use crate::structures::geo::Rgb;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

/// Терминал: код на корпусе, где стоит, заголовок, цвет экрана и строки текста (по строке экрана).
pub struct Info {
    pub code: &'static str,
    pub place: &'static str,
    pub title: &'static str,
    pub screen: Rgb,
    pub lines: &'static [&'static str],
}

/// Подсказка под счётчиком.
pub const HINT: &str = "Колесо мыши — листать.\nЛКМ по тексту — показать сразу.";

/// Шаг прокрутки текста за щелчок колеса, px.
const SCROLL_STEP: f32 = 40.0;

/// Прокручиваемая часть экрана с текстом.
#[derive(Component)]
pub(super) struct TermScroll;

/// 0–5 — терминалы сектора 01–06 (`layout::TERMINALS`), 6 — склад главного корпуса (`hq::TERMINAL`).
pub const INFO: [Info; 7] = [
    Info {
        code: "T-01",
        place: "Лифтовая",
        title: "ПРОЕКТ TWILIGHT",
        screen: [0.30, 0.95, 0.45],
        lines: &[
            "КОРПОРАЦИЯ VELORA",
            "ИССЛЕДОВАТЕЛЬСКОЕ ПОДРАЗДЕЛЕНИЕ ORION-9",
            "",
            "ПРОЕКТ: TWILIGHT",
            "СТАТУС: АКТИВЕН",
            "СРЕДА: KEPLER",
            "КУРАТОР: ORION-9",
            "",
            "TWILIGHT — контролируемая симуляционная среда, разработанная для проведения долгосрочных минералогических исследований и испытаний ресурсов.",
            "",
            "Все процессы окружающей среды моделируются в пределах установленного сектора.",
            "",
            "СООТНОШЕНИЕ ВРЕМЕНИ:",
            "",
            "1 час во внешнем мире = 6,5 дней внутри симуляции.",
            "",
            "Несанкционированный доступ к административным системам симуляции запрещён.",
        ],
    },
    Info {
        code: "T-02",
        place: "Главный зал",
        title: "РЕЕСТР ТЕСТИРОВЩИКОВ",
        screen: [0.35, 1.0, 0.55],
        lines: &[
            "ВНУТРЕННЯЯ БАЗА ДАННЫХ ПЕРСОНАЛА",
            "",
            "ID ТЕСТИРОВЩИКА: PLAYER_0",
            "КЛАССИФИКАЦИЯ: ПРЕДЫДУЩИЙ ТЕСТИРОВЩИК",
            "СТАТУС: АКТИВЕН",
            "ТЕКУЩЕЕ МЕСТОПОЛОЖЕНИЕ: СЕКТОР 7",
            "",
            "ЗАПОЛНЕНИЕ МИНЕРАЛОГИЧЕСКОЙ ТАБЛИЦЫ: ПОЧТИ ЗАВЕРШЕНО.",
            "",
            "PLAYER_0 был назначен на программу испытаний TWILIGHT до начала текущего цикла тестирования.",
            "",
            "Профиль тестировщика остаётся активным.",
            "",
            "Дополнительная информация ограничена уровнем доступа.",
        ],
    },
    Info {
        code: "T-03",
        place: "Серверная",
        title: "ОТЧЁТ ПО СЕКТОРУ 7",
        screen: [0.30, 0.90, 0.80],
        lines: &[
            "ВНУТРЕННИЙ ОТЧЁТ VELORA",
            "ОГРАНИЧЕННЫЙ ДОСТУП",
            "",
            "ОБЪЕКТ: PLAYER_0",
            "МЕСТОПОЛОЖЕНИЕ: СЕКТОР 7",
            "",
            "В профиле предыдущего тестировщика обнаружена аномалия.",
            "",
            "Профиль продолжает повторять одну и ту же последовательность событий.",
            "",
            "Стандартные процедуры завершения не устранили проблему.",
            "",
            "Профиль остаётся активным.",
            "",
            "Дополнительные сведения отсутствуют на данном уровне доступа.",
        ],
    },
    Info {
        code: "T-04",
        place: "Генераторная",
        title: "ТАБЛИЦА ЛАРБАДОРА",
        screen: [1.0, 0.68, 0.20],
        lines: &[
            "ОТДЕЛ МИНЕРАЛОГИЧЕСКИХ ИССЛЕДОВАНИЙ",
            "",
            "ЦЕЛЬ: ЗАПОЛНЕНИЕ ТАБЛИЦЫ ЛАРБАДОРА.",
            "",
            "Текущий цикл испытаний предусматривает обнаружение и регистрацию всех предусмотренных образцов минералов.",
            "",
            "Таблица является основным показателем успешного завершения эксперимента TWILIGHT.",
            "",
            "ВАЖНО:",
            "",
            "Заполнение таблицы не гарантирует освобождение тестировщика.",
        ],
    },
    Info {
        code: "T-05",
        place: "Архив",
        title: "КРАЙНИЙ СРОК ПРОЕКТА",
        screen: [0.45, 0.95, 0.40],
        lines: &[
            "КОРПОРАЦИЯ VELORA",
            "СТАТУС ПРОЕКТА: КРИТИЧЕСКИЙ",
            "",
            "TWILIGHT приближается к установленному сроку завершения.",
            "",
            "Таблица Ларбадора должна быть заполнена до наступления крайнего срока.",
            "",
            "В случае невыполнения поставленной цели симуляция будет направлена на удаление.",
            "",
            "Все активные профили тестировщиков будут затронуты.",
            "",
            "Решение окончательное.",
        ],
    },
    Info {
        code: "T-06",
        place: "Склеп",
        title: "ЗАКРЫТЫЙ АРХИВ",
        screen: [0.60, 0.85, 0.35],
        lines: &[
            "УРОВЕНЬ ДОСТУПА: НЕИЗВЕСТЕН",
            "",
            "АРХИВ: PLAYER_0",
            "СТАТУС: ЧАСТИЧНО ВОССТАНОВЛЕН",
            "",
            "Некоторые записи предыдущего цикла испытаний остаются недоступными.",
            "",
            "Имеющейся информации недостаточно для восстановления полной последовательности произошедших событий.",
            "",
            "Обнаружена одна восстановленная запись из КПК:",
            "",
            "«Не верь, что заполненная таблица = выход».",
            "",
            "КОНЕЦ ВОССТАНОВЛЕННЫХ ДАННЫХ.",
        ],
    },
    Info {
        code: "T-07",
        place: "Склад корпуса",
        title: "АРХИВ НОВОСТЕЙ",
        screen: [0.35, 0.95, 0.50],
        lines: &[
            "ORION NEWS NETWORK",
            "ВЫПУСК № 1842",
            "",
            "КАТЕГОРИЯ: НАУКА И ТЕХНОЛОГИИ",
            "ДАТА: [ДАННЫЕ ПОВРЕЖДЕНЫ]",
            "СТАТУС: АРХИВНАЯ ЗАПИСЬ",
            "",
            "[ВЕДУЩИЙ]",
            "",
            "Добрый вечер. Главная новость сегодняшнего выпуска — объявление о начале совместного исследовательского проекта Flooded Outskirts.",
            "",
            "Корпорации Velora, Potato Exploration Studio и NASA-5 подтвердили сотрудничество в рамках создания новой исследовательской среды.",
            "",
            "[РЕПОРТЁР]",
            "",
            "Согласно опубликованной информации, проект предусматривает создание цифровой копии целой океанической планеты в масштабе один к одному.",
            "",
            "Главная задача экспедиции — исследование Мирового океана и достижение полного картографирования его подводных территорий.",
            "",
            "Особое внимание будет уделено глубоководным разломам, затопленным пещерам и подводным тоннелям.",
            "",
            "Для работы в труднодоступных областях планируется использовать специализированное оборудование, включая гидравлический инструмент Pressure Hammer.",
            "",
            "[ВЕДУЩИЙ]",
            "",
            "Представители Potato Exploration Studio заявили, что проект откроет новые возможности для изучения океанических экосистем и ранее недоступных подводных территорий.",
            "",
            "Представители Velora пока не прокомментировали техническую основу новой симуляции.",
            "",
            "Запуск исследовательской программы ожидается в ближайшее время.",
            "",
            "На этом сегодняшний выпуск завершён.",
            "",
            "[КОНЕЦ ТРАНСЛЯЦИИ]",
            "",
            "ORION NEWS NETWORK",
            "СОХРАНЕНИЕ ЗАПИСИ ЗАВЕРШЕНО.",
        ],
    },
];

const BEIGE: Color = Color::srgb_u8(0xd9, 0xcb, 0xa3);
const BEIGE_DARK: Color = Color::srgb_u8(0x8f, 0x7f, 0x5a);
const INK: Color = Color::srgb_u8(0x3b, 0x31, 0x22);
const BLACK: Color = Color::srgb(5.0 / 255.0, 8.0 / 255.0, 5.0 / 255.0);
/// Букв в секунду при печати текста на экране.
const TYPE_SPEED: f32 = 90.0;

#[derive(Component)]
#[require(crate::ui_flicker::Terminal)]
pub(super) struct TermRoot;
#[derive(Component)]
#[require(crate::cursor::Clickable)]
pub(super) struct TermClose;
/// Чёрный экран окна: его свет красится в цвет терминала.
#[derive(Component)]
pub(super) struct TermScreen;
/// Текст окна: что в нём показывать.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub(super) enum Slot {
    Header,
    Title,
    Status,
    Count,
    Body,
    Note,
}

fn color(c: Rgb, k: f32) -> Color {
    Color::srgb((c[0] * k).min(1.0), (c[1] * k).min(1.0), (c[2] * k).min(1.0))
}

fn text(fonts: &crate::style::Fonts, s: &str, size: f32, color: Color) -> impl Bundle {
    (Text::new(s), fonts.text(size), TextColor(color))
}

pub(super) fn spawn_ui(mut commands: Commands, root: Query<Entity, With<PanelRoot>>, done: Query<(), With<TermRoot>>, fonts: Res<crate::style::Fonts>) {
    let (Ok(root), true) = (root.single(), done.is_empty()) else {
        return;
    };
    let green = color(INFO[0].screen, 1.0);
    commands.entity(root).with_children(|r| {
        r.spawn((
            TermRoot,
            Node {
                width: Val::Px(920.0),
                height: Val::Px(540.0),
                padding: UiRect::all(Val::Px(14.0)),
                border: UiRect::all(Val::Px(6.0)),
                flex_direction: FlexDirection::Column,
                display: Display::None,
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(BEIGE),
            BorderColor::all(BEIGE_DARK),
        ))
        .with_children(|b| {
            b.spawn(Node { justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, margin: UiRect::bottom(Val::Px(10.0)), ..default() }).with_children(|h| {
                h.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(10.0), ..default() }).with_children(|l| {
                    l.spawn((Node { width: Val::Px(10.0), height: Val::Px(10.0), ..default() }, BackgroundColor(green)));
                    l.spawn((Slot::Header, text(&fonts, "VELORA", 18.0, INK)));
                });
                h.spawn((
                    TermClose,
                    RelativeCursorPosition::default(),
                    Node { padding: UiRect::axes(Val::Px(16.0), Val::Px(5.0)), border: UiRect::all(Val::Px(2.0)), ..default() },
                    BackgroundColor(BEIGE_DARK),
                    BorderColor::all(INK),
                ))
                .with_children(|c| {
                    c.spawn(text(&fonts, "Назад", 16.0, Color::WHITE));
                });
            });
            b.spawn((
                Node { flex_grow: 1.0, column_gap: Val::Px(16.0), padding: UiRect::all(Val::Px(12.0)), border: UiRect::all(Val::Px(3.0)), overflow: Overflow::clip(), ..default() },
                BackgroundColor(BLACK), crate::term_fx::CrtScreen::default(), TermScreen,
                BorderColor::all(Color::srgb_u8(0x3a, 0x35, 0x28)),
            ))
            .with_children(|s| {
                // Слева: что за терминал и сколько прочитано.
                s.spawn((
                    Node {
                        width: Val::Px(260.0),
                        flex_shrink: 0.0,
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(10.0),
                        padding: UiRect::right(Val::Px(14.0)),
                        border: UiRect::right(Val::Px(1.0)),
                        ..default()
                    },
                    BorderColor::all(color(INFO[0].screen, 0.45)),
                ))
                .with_children(|l| {
                    l.spawn((Slot::Status, text(&fonts, "", 15.0, green)));
                    l.spawn((Slot::Count, text(&fonts, "", 13.0, green)));
                    l.spawn((Slot::Note, text(&fonts, HINT, 13.0, green)));
                });
                // Справа: заголовок и текст.
                s.spawn(Node { flex_grow: 1.0, flex_direction: FlexDirection::Column, row_gap: Val::Px(10.0), ..default() }).with_children(|r| {
                    r.spawn((Slot::Title, text(&fonts, "", 20.0, green)));
                    r.spawn((
                        TermScroll,
                        Node { flex_grow: 1.0, min_height: Val::Px(0.0), flex_direction: FlexDirection::Column, overflow: Overflow::scroll_y(), ..default() },
                        ScrollPosition::default(),
                        RelativeCursorPosition::default(),
                    ))
                    .with_children(|t| {
                        t.spawn((Slot::Body, text(&fonts, "", 15.0, green)));
                    });
                });
            });
        });
    });
}

pub(super) fn window_input(
    mouse: Res<ButtonInput<MouseButton>>,
    mut books: ResMut<Books>,
    close: Query<&RelativeCursorPosition, With<TermClose>>,
    mut wheel: MessageReader<bevy::input::mouse::MouseWheel>,
    mut scroll: Query<(&mut ScrollPosition, &RelativeCursorPosition, &ComputedNode), With<TermScroll>>,
    mut skip: ResMut<SkipTyping>,
) {
    let mut dy = 0.0;
    for ev in wheel.read() {
        dy -= match ev.unit {
            bevy::input::mouse::MouseScrollUnit::Line => ev.y * SCROLL_STEP,
            bevy::input::mouse::MouseScrollUnit::Pixel => ev.y,
        };
    }
    if books.terminal.is_none() {
        return;
    }
    if let Ok((mut pos, cur, node)) = scroll.single_mut() {
        if mouse.just_pressed(MouseButton::Left) && cur.cursor_over() {
            skip.0 = true;
        }
        if dy != 0.0 {
            let s = node.inverse_scale_factor();
            let max = ((node.content_size().y - node.size().y) * s).max(0.0);
            pos.0.y = (pos.0.y + dy).clamp(0.0, max);
        }
    }
    if mouse.just_pressed(MouseButton::Left) && close.iter().any(|c| c.cursor_over()) {
        books.terminal = None;
    }
}

/// ЛКМ по тексту: допечатать сразу (сбрасывается при открытии другого терминала).
#[derive(Resource, Default)]
pub(super) struct SkipTyping(pub bool);

/// Строки окна для терминала `i`: заголовок, статус, счётчик и текст (печатается по буквам).
fn texts(i: usize, st: &SectorState, shown: f32) -> [(Slot, String); 5] {
    let info = &INFO[i];
    let body: String = crate::lang::tr(&info.lines.join("\n"));
    let n = (shown * TYPE_SPEED) as usize;
    let mut typed: String = body.chars().take(n).collect();
    if n < body.chars().count() {
        typed.push('█');
    }
    let read = st.read.iter().filter(|r| **r).count();
    [
        (Slot::Header, format!("VELORA  TERMINAL {}", info.code)),
        (Slot::Title, format!("> {}", info.title)),
        (Slot::Status, format!("{}\nМЕСТО: {}\nСТАТУС: ПРОЧИТАН", info.code, info.place.to_uppercase())),
        (Slot::Count, format!("ТЕРМИНАЛЫ СЕКТОРА: {read}/{}", INFO.len())),
        (Slot::Body, typed),
    ]
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(super) fn draw_window(
    time: Res<Time>,
    books: Res<Books>,
    ui: Res<InventoryUi>,
    st: Res<SectorState>,
    mut root: Query<&mut Node, With<TermRoot>>,
    mut q: Query<(&Slot, &mut Text, &mut TextColor)>,
    mut opened: Local<Option<(usize, f32)>>,
    mut skip: ResMut<SkipTyping>,
    mut scroll: Query<&mut ScrollPosition, With<TermScroll>>,
    mut glow: Query<&mut crate::term_fx::CrtScreen, With<TermScreen>>,
) {
    if ui.closing() {
        return;
    }
    let on = books.terminal.filter(|_| ui.open).map(|i| i as usize).filter(|i| *i < INFO.len());
    for mut n in &mut root {
        let want = if on.is_some() { Display::Flex } else { Display::None };
        if n.display != want {
            n.display = want;
        }
    }
    let Some(i) = on else {
        *opened = None;
        return;
    };
    let now = time.elapsed_secs();
    if opened.is_none_or(|(j, _)| j != i) {
        *opened = Some((i, now));
        skip.0 = false;
        for mut p in &mut scroll {
            p.0.y = 0.0;
        }
    }
    let since = if skip.0 { 1.0e6 } else { opened.map_or(0.0, |(_, t)| now - t) };
    let lines = texts(i, &st, since);
    let c = INFO[i].screen;
    for mut g in &mut glow {
        g.glow = color(c, 1.0);
    }
    for (slot, mut t, mut tc) in &mut q {
        if let Some((_, s)) = lines.iter().find(|(k, _)| k == slot)
            && t.0 != *s
        {
            t.0 = s.clone();
        }
        let want = match slot {
            Slot::Header => INK,
            Slot::Note | Slot::Count => color(c, 0.55),
            _ => color(c, 1.0),
        };
        if tc.0 != want {
            tc.0 = want;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_terminal_has_real_text() {
        // Все терминалы сектора и ещё один — на складе главного корпуса.
        assert_eq!(INFO.len(), super::super::layout::TERMINALS.len() + 1);
        for (k, info) in INFO.iter().enumerate() {
            assert!(info.lines.len() > 3);
            assert!(info.lines.iter().all(|l| !l.contains("ЗАГЛУШКА")), "{} с заглушкой", info.code);
            assert_eq!(info.code, format!("T-0{}", k + 1));
        }
    }

    #[test]
    fn text_types_out() {
        let st = SectorState::default();
        let early = texts(1, &st, 0.1);
        let late = texts(1, &st, 100.0);
        let body = |t: &[(Slot, String); 5]| t.iter().find(|(k, _)| *k == Slot::Body).map(|(_, s)| s.clone()).unwrap_or_default();
        assert!(body(&early).chars().count() < body(&late).chars().count());
        assert!(!body(&late).ends_with('█'));
    }
}
