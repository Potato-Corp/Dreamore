//! «Прогрессия» (правка 2026-12-16: «менее скучное окно»): звание за найденное, живая шкала с медалями,
//! ближайшая цель и бестиарии, где значок под мышью растёт и называет себя. При открытии карточки
//! въезжают по очереди, шкалы растут, проценты набегают, значки выскакивают волной.
//! Без «Живого интерфейса» всё сразу на месте.

use super::*;
use crate::camp::ore::Mineral;
use crate::fishing::species::{Home, Species};
use crate::inventory::Item;
use crate::inventory::ui::ItemIcons;

pub(super) struct Progress {
    pub meta: Meta,
    pub fish: Vec<Species>,
    pub ore: Vec<Mineral>,
    /// Остальные предметы и клетки таблицы Ларбадора: найдено, всего.
    pub items: (usize, usize),
    pub table: (usize, usize),
    /// Среднее по рыбам, минералам и предметам (0..1).
    pub total: f32,
}

/// Последний свой мир: мир патча и тестовый не в счёт.
pub(super) fn last_world() -> Option<Meta> {
    save::list().into_iter().find(|m| m.id != crate::patchworld::SAVE_ID && m.id != crate::testworld::SAVE_ID)
}

pub(super) fn progress_of(meta: Meta, seen: Vec<Item>, cells: Vec<u8>) -> Progress {
    use std::collections::HashSet;
    let (fish_all, ore_all) = (Species::ALL, Mineral::ALL);
    let fish: Vec<_> = fish_all.into_iter().filter(|s| seen.contains(&Item::Fish(*s))).collect();
    let ore: Vec<_> = ore_all.into_iter().filter(|m| seen.contains(&Item::Ore(*m))).collect();
    let rest: Vec<Item> = Item::all().into_iter().filter(|i| !matches!(i, Item::Fish(_) | Item::Ore(_))).collect();
    let items = (rest.iter().filter(|i| seen.contains(i)).count(), rest.len());
    let all = crate::larbador::CELLS;
    let table = (cells.into_iter().filter(|n| (1..=all).contains(n)).collect::<HashSet<_>>().len(), all as usize);
    let part = |a: usize, b: usize| a as f32 / b.max(1) as f32;
    let total = (part(fish.len(), fish_all.len()) + part(ore.len(), ore_all.len()) + part(items.0, items.1)) / 3.0;
    Progress { meta, fish, ore, items, table, total }
}

/// Звания: с какого процента найденного.
const RANKS: [(u32, &str); 6] = [(0, "Новичок"), (10, "Собиратель"), (25, "Искатель"), (50, "Знаток"), (75, "Мастер"), (100, "Легенда Dreamore")];

/// Номер звания при `total` (0..1).
fn rank(total: f32) -> usize {
    let p = (total * 100.0 + 1e-3) as u32;
    RANKS.iter().rposition(|r| p >= r.0).unwrap_or(0)
}

/// Ближайшая цель одной строкой.
fn goal(p: &Progress) -> String {
    let need = crate::books::Discovered::irradiator_need();
    if p.ore.len() < need {
        format!("Цель: минералов до Облучателя — {}", need - p.ore.len())
    } else if p.table.0 < p.table.1 {
        format!("Цель: клеток таблицы Ларбадора — {}", p.table.1 - p.table.0)
    } else if p.fish.len() < Species::ALL.len() {
        format!("Цель: рыб до полного бестиария — {}", Species::ALL.len() - p.fish.len())
    } else {
        "Всё главное найдено!".into()
    }
}

/// Движение при открытии окна. Время — с появления узла.
#[derive(Component)]
pub(super) struct Intro {
    kind: Kind,
    delay: f32,
    secs: f32,
    t: f32,
}

enum Kind {
    /// Ширина шкалы, %.
    Width(f32),
    /// Число растёт: до какого и что после него.
    Count(f32, &'static str),
    /// Значок выскакивает.
    Pop,
    /// Карточка въезжает снизу.
    Rise,
}

impl Intro {
    fn new(kind: Kind, delay: f32, secs: f32) -> Self {
        Self { kind, delay, secs, t: 0.0 }
    }
}

/// С небольшим перелётом.
fn back(x: f32) -> f32 {
    let x = x - 1.0;
    1.0 + 2.4 * x * x * x + 1.4 * x * x
}

#[allow(clippy::type_complexity)]
pub(super) fn run_intro(time: Res<Time<Real>>, settings: Res<Settings>, mut q: Query<(&mut Intro, &mut Node, Option<&mut Text>, Option<&mut UiTransform>)>) {
    // Кадр, в котором строилось окно, долгий.
    let dt = time.delta_secs().min(1.0 / 30.0);
    for (mut a, mut node, text, tf) in &mut q {
        if a.t > a.delay + a.secs {
            continue;
        }
        a.t = if settings.ui_motion { a.t + dt } else { f32::MAX };
        let x = ((a.t - a.delay) / a.secs).clamp(0.0, 1.0);
        let ease = 1.0 - (1.0 - x).powi(3);
        match a.kind {
            Kind::Width(to) => node.width = Val::Percent(to * ease),
            Kind::Count(to, post) => {
                if let Some(mut s) = text {
                    let now = format!("{:.0}{post}", to * ease);
                    if s.0 != now {
                        s.0 = now;
                    }
                }
            }
            Kind::Pop => {
                if let Some(mut tf) = tf {
                    tf.scale = Vec2::splat(back(x).max(0.0));
                }
            }
            Kind::Rise => {
                if let Some(mut tf) = tf {
                    tf.translation = Val2::px(0.0, 46.0 * (1.0 - ease));
                }
            }
        }
    }
}

/// Клетка бестиария: предмет, найден ли, в какой карточке.
#[derive(Component)]
#[require(RelativeCursorPosition, UiTransform)]
pub(super) struct Cell(Item, bool, u8);

/// Подпись карточки: имя того, что под мышью.
#[derive(Component)]
pub(super) struct CellName(u8, String);

/// Значок под мышью растёт, карточка называет его.
pub(super) fn hover_cells(
    time: Res<Time<Real>>,
    mut cells: Query<(&Cell, &RelativeCursorPosition, &mut UiTransform, &mut ZIndex, &Intro)>,
    mut names: Query<(&CellName, &mut Text, &mut TextColor)>,
) {
    let k = 1.0 - (-18.0 * time.delta_secs().min(0.1)).exp();
    let mut over: [Option<(Item, bool)>; 2] = [None; 2];
    for (c, at, mut tf, mut z, intro) in &mut cells {
        if intro.t <= intro.delay + intro.secs {
            continue;
        }
        if at.cursor_over {
            over[usize::from(c.2)] = Some((c.0, c.1));
        }
        let want = if at.cursor_over { 1.45 } else { 1.0 };
        if (tf.scale.x - want).abs() > 1e-3 {
            let s = tf.scale.x + (want - tf.scale.x) * k;
            tf.scale = Vec2::splat(if (s - want).abs() < 0.004 { want } else { s });
        }
        z.set_if_neq(ZIndex(i32::from(at.cursor_over)));
    }
    for (n, mut t, mut color) in &mut names {
        let (s, c) = match over[usize::from(n.0)] {
            Some((item, true)) => (crate::lang::tr(item.name()).to_string(), Color::srgb(1.0, 0.86, 0.45)),
            Some((_, false)) => (crate::lang::tr("??? — ещё не найдено").to_string(), Color::srgb(0.70, 0.76, 0.95)),
            None => (n.1.clone(), SOFT),
        };
        if t.0 != s {
            t.0 = s;
        }
        color.set_if_neq(TextColor(c));
    }
}

const SOFT: Color = Color::srgb(0.85, 0.94, 1.0);
const GOLD: Color = Color::srgb(1.0, 0.82, 0.30);
const BLUE: Color = Color::srgb(0.40, 0.86, 1.0);
const VIOLET: Color = Color::srgb(0.82, 0.56, 1.0);
const GREEN: Color = Color::srgb(0.50, 0.96, 0.60);

/// Карточка своего цвета; `order` — какой по счёту въезжает.
fn card(l: &mut ChildSpawnerCommands, color: Color, width: Val, order: u32, inside: impl FnOnce(&mut ChildSpawnerCommands)) {
    let free = width == Val::Auto;
    l.spawn((
        Intro::new(Kind::Rise, 0.07 * order as f32, 0.45),
        UiTransform::default(),
        Node {
            width,
            flex_grow: if free { 1.0 } else { 0.0 },
            flex_basis: if free { Val::Px(0.0) } else { Val::Auto },
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(6.0),
            padding: UiRect::axes(Val::Px(18.0), Val::Px(12.0)),
            border: UiRect::all(Val::Px(1.5)),
            border_radius: BorderRadius::all(Val::Px(18.0)),
            ..default()
        },
        gradient(2.4, &[color.mix(&Color::srgb(0.05, 0.05, 0.25), 0.62).with_alpha(0.62), Color::srgba(0.04, 0.04, 0.20, 0.55)]),
        BorderColor::all(color.with_alpha(0.38)),
        lift(16.0, 0.35),
    ))
    .with_children(inside);
}

/// Шкала: тёмная дорожка и заливка, которая вырастает при открытии.
fn bar(p: &mut ChildSpawnerCommands, k: f32, color: Color, delay: f32) {
    p.spawn((
        Node { width: Val::Percent(100.0), height: Val::Px(10.0), border_radius: BorderRadius::all(Val::Px(5.0)), overflow: Overflow::clip(), ..default() },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.08, 0.60)),
    ))
    .with_children(|t| {
        t.spawn((
            Intro::new(Kind::Width(100.0 * k.clamp(0.0, 1.0)), delay, 0.9),
            Node { width: Val::Percent(0.0), height: Val::Percent(100.0), border_radius: BorderRadius::all(Val::Px(5.0)), ..default() },
            horizontal(&[color.mix(&Color::srgb(0.20, 0.10, 0.50), 0.45), color]),
        ));
    });
}

/// Большая шкала: живой градиент и медали званий.
fn medals(p: &mut ChildSpawnerCommands, f: &Fonts, total: f32) {
    let now = rank(total);
    p.spawn(Node { width: Val::Percent(100.0), height: Val::Px(52.0), padding: UiRect::right(Val::Px(16.0)), ..default() }).with_children(|r| {
        r.spawn(Node { width: Val::Percent(100.0), height: Val::Px(52.0), ..default() }).with_children(|r| {
            let track = |w: f32| Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(6.0),
                width: Val::Percent(w),
                height: Val::Px(20.0),
                border_radius: BorderRadius::all(Val::Px(10.0)),
                ..default()
            };
            r.spawn((track(100.0), BackgroundColor(Color::srgba(0.0, 0.0, 0.08, 0.60))));
            r.spawn((
                Intro::new(Kind::Width(100.0 * total.clamp(0.0, 1.0)), 0.25, 1.2),
                FxButton::new(Look::Warm(Tone::Sunset), "progress".into(), 0.0, Depth::FLAT),
                track(0.0),
            ));
            for (i, (at, name)) in RANKS.iter().enumerate().skip(1) {
                let on = i <= now;
                // Полученная медаль выскакивает, когда до неё доходит шкала.
                let delay = if on { 0.25 + 1.2 * (1.0 - (1.0 - *at as f32 / (total * 100.0).max(1.0)).max(0.0).cbrt()) } else { 0.25 };
                r.spawn((
                    Intro::new(Kind::Pop, delay, 0.35),
                    UiTransform::default(),
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Percent(*at as f32),
                        top: Val::Px(0.0),
                        margin: UiRect::left(Val::Px(-16.0)),
                        width: Val::Px(32.0),
                        height: Val::Px(32.0),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        border: UiRect::all(Val::Px(2.0)),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(if on { Color::srgb(0.96, 0.60, 0.14) } else { Color::srgb(0.13, 0.13, 0.34) }),
                    BorderColor::all(if on { Color::srgb(1.0, 0.92, 0.60) } else { Color::srgba(0.72, 0.80, 1.0, 0.45) }),
                ))
                .with_children(|m| {
                    let ink = if on { Color::WHITE } else { Color::srgba(0.72, 0.80, 1.0, 0.55) };
                    m.spawn((Text::new("★"), crate::lang::Verbatim, TextFont { font: f.symbol.clone().into(), font_size: 17.0.into(), ..default() }, TextColor(ink)));
                });
                // Подпись под медалью: у последней — левее, чтобы не вылезла.
                let end = *at == 100;
                r.spawn(Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(*at as f32),
                    top: Val::Px(35.0),
                    width: Val::Px(130.0),
                    margin: UiRect::left(Val::Px(if end { -114.0 } else { -65.0 })),
                    justify_content: if end { JustifyContent::FlexEnd } else { JustifyContent::Center },
                    ..default()
                })
                .with_children(|l| text(l, f, *name, 12.0, if on { GOLD } else { SOFT.with_alpha(0.65) }));
            }
        });
    });
}

/// Клетки бестиария: найденное — цветной значок, остальное — тёмный силуэт.
fn icon_grid(c: &mut ChildSpawnerCommands, icons: Option<&ItemIcons>, cell: f32, card: u8, color: Color, list: impl Iterator<Item = (Item, bool)>) {
    c.spawn(Node { width: Val::Percent(100.0), flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(4.0), row_gap: Val::Px(4.0), ..default() }).with_children(|g| {
        for (i, (item, known)) in list.enumerate() {
            g.spawn((
                Cell(item, known, card),
                // Волна по сетке слева направо и сверху вниз.
                Intro::new(Kind::Pop, 0.22 + 0.028 * (i % 13 + 2 * (i / 13)) as f32, 0.32),
                ZIndex(0),
                Node {
                    width: Val::Px(cell),
                    height: Val::Px(cell),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border: UiRect::all(Val::Px(1.5)),
                    border_radius: BorderRadius::all(Val::Px(9.0)),
                    ..default()
                },
                BackgroundColor(if known { color.mix(&Color::srgb(0.08, 0.08, 0.32), 0.60) } else { Color::srgba(0.08, 0.09, 0.30, 0.55) }),
                BorderColor::all(if known { color.with_alpha(0.75) } else { Color::NONE }),
            ))
            .with_children(|b| {
                if let Some(icon) = icons.and_then(|i| i.0.get(&item)) {
                    b.spawn((
                        ImageNode { image: icon.clone(), color: if known { Color::WHITE } else { Color::srgba(0.01, 0.01, 0.08, 0.80) }, ..default() },
                        Node { width: Val::Px(26.0), height: Val::Px(26.0), ..default() },
                    ));
                }
            });
        }
    });
}

/// Шапка карточки: название, строка-подсказка под ним (номер сетки) и крупный счёт справа.
fn head(c: &mut ChildSpawnerCommands, f: &Fonts, name: &str, grid: Option<u8>, (have, all): (usize, usize), color: Color) {
    c.spawn(Node { width: Val::Percent(100.0), justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, ..default() }).with_children(|r| {
        r.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|l| {
            text(l, f, name, if grid.is_some() { 19.0 } else { 16.0 }, Color::WHITE);
            if let Some(card) = grid {
                let hint = crate::lang::tr("Наведи на значок — узнаешь имя").to_string();
                l.spawn((CellName(card, hint.clone()), crate::lang::Verbatim, Text::new(hint), tfont(f, 13.0), TextColor(SOFT)));
            }
        });
        r.spawn(Node { align_items: AlignItems::FlexEnd, ..default() }).with_children(|n| {
            let size = if grid.is_some() { 30.0 } else { 22.0 };
            n.spawn((Intro::new(Kind::Count(have as f32, ""), 0.2, 0.9), Text::new("0"), crate::lang::Verbatim, tfont(f, size), TextColor(color), shadow()));
            n.spawn((Text::new(format!("/{all}")), crate::lang::Verbatim, tfont(f, size * 0.6), TextColor(SOFT.with_alpha(0.75)), shadow()));
        });
    });
}

/// Подпись слева, маленькая шкала справа.
fn row(c: &mut ChildSpawnerCommands, f: &Fonts, name: &str, (have, all): (usize, usize), color: Color, delay: f32) {
    c.spawn(Node { width: Val::Percent(100.0), align_items: AlignItems::Center, column_gap: Val::Px(10.0), ..default() }).with_children(|row| {
        row.spawn(Node { width: Val::Px(200.0), flex_shrink: 0.0, ..default() }).with_children(|l| text(l, f, format!("{}: {have}/{all}", crate::lang::tr(name)), 14.0, SOFT));
        row.spawn(Node { flex_grow: 1.0, ..default() }).with_children(|l| bar(l, have as f32 / all.max(1) as f32, color, delay));
    });
}

/// Последний мир с целью, звание и шкала, бестиарии рыб и минералов, таблица Ларбадора, предметы
/// и место под достижения (их пользователь сделает позже).
pub(super) fn progress_screen(commands: &mut Commands, f: &Fonts, now: Option<Progress>, icons: Option<&ItemIcons>) {
    let line = || Node { width: Val::Percent(100.0), column_gap: Val::Px(14.0), ..default() };
    let between = || Node { width: Val::Percent(100.0), justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, column_gap: Val::Px(10.0), ..default() };
    full(commands, 0.35).with_children(|root| {
        let mut panel = panel_node(if now.is_some() { 1190.0 } else { 620.0 });
        panel.0.padding = UiRect::all(Val::Px(18.0));
        panel.0.row_gap = Val::Px(11.0);
        root.spawn((panel, FitPanel(Vec2::new(1220.0, 716.0)))).with_children(|p| {
            text(p, f, "Прогрессия", 30.0, Color::WHITE);
            let Some(now) = now else {
                text(p, f, "Миров пока нет. Нажми «Играть» и создай первый.", 18.0, SOFT);
                return_button(p, f, "Вернуться", Act::Back, 220.0, Look::Calm);
                return;
            };
            p.spawn(line()).with_children(|l| {
                card(l, BLUE, Val::Px(400.0), 0, |c| {
                    c.spawn(between()).with_children(|r| {
                        r.spawn(Node { flex_shrink: 1.0, min_width: Val::Px(0.0), flex_direction: FlexDirection::Column, overflow: Overflow::clip_x(), ..default() }).with_children(|n| {
                            text(n, f, "Последний мир", 13.0, SOFT.with_alpha(0.7));
                            text(n, f, now.meta.name.clone(), 22.0, Color::WHITE);
                        });
                        small(r, f, "Продолжить", Act::Load(now.meta.id.clone()), 140.0);
                    });
                    text(c, f, format!("{} · {}", playtime(now.meta.playtime), ago(now.meta.saved)), 14.0, SOFT);
                    text(c, f, goal(&now), 15.0, GOLD);
                });
                card(l, GOLD, Val::Auto, 1, |c| {
                    c.spawn(between()).with_children(|r| {
                        let at = rank(now.total);
                        r.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|l| {
                            text(l, f, RANKS[at].1, 25.0, GOLD);
                            let next = match RANKS.get(at + 1) {
                                Some((need, _)) => format!("До следующего звания: {}%", (*need as f32 - now.total * 100.0).ceil().max(1.0)),
                                None => "Найдено всё!".into(),
                            };
                            text(l, f, next, 14.0, SOFT);
                        });
                        r.spawn((Intro::new(Kind::Count(now.total * 100.0, "%"), 0.25, 1.2), Text::new("0%"), crate::lang::Verbatim, tfont(f, 42.0), TextColor(Color::WHITE), shadow()));
                    });
                    medals(c, f, now.total);
                });
            });
            p.spawn(line()).with_children(|l| {
                card(l, BLUE, Val::Auto, 2, |c| {
                    head(c, f, "Бестиарий рыб", Some(0), (now.fish.len(), Species::ALL.len()), BLUE);
                    for (i, (home, color)) in Home::ALL.into_iter().zip([BLUE, GOLD]).enumerate() {
                        let have = now.fish.iter().filter(|s| s.home() == home).count();
                        let all = Species::ALL.into_iter().filter(|s| s.home() == home).count();
                        row(c, f, home.name(), (have, all), color, 0.35 + 0.1 * i as f32);
                    }
                    let list = Home::ALL.into_iter().flat_map(|h| Species::ALL.into_iter().filter(move |s| s.home() == h));
                    icon_grid(c, icons, 38.0, 0, BLUE, list.map(|s| (Item::Fish(s), now.fish.contains(&s))));
                });
                card(l, VIOLET, Val::Auto, 3, |c| {
                    head(c, f, "Бестиарий минералов", Some(1), (now.ore.len(), Mineral::ALL.len()), VIOLET);
                    row(c, f, "Все минералы", (now.ore.len(), Mineral::ALL.len()), VIOLET, 0.4);
                    let need = crate::books::Discovered::irradiator_need();
                    row(c, f, "До Облучателя", (now.ore.len().min(need), need), GREEN, 0.5);
                    icon_grid(c, icons, 36.0, 1, VIOLET, Mineral::ALL.into_iter().map(|m| (Item::Ore(m), now.ore.contains(&m))));
                });
            });
            p.spawn(line()).with_children(|l| {
                for (i, (name, part, color)) in [("Таблица Ларбадора", now.table, GOLD), ("Предметы", now.items, GREEN)].into_iter().enumerate() {
                    card(l, color, Val::Auto, 4 + i as u32, |c| {
                        head(c, f, name, None, part, color);
                        bar(c, part.0 as f32 / part.1.max(1) as f32, color, 0.55 + 0.1 * i as f32);
                    });
                }
                card(l, SOFT, Val::Auto, 6, |c| {
                    text(c, f, "Достижения", 16.0, Color::srgba(1.0, 1.0, 1.0, 0.6));
                    text(c, f, "Скоро", 14.0, GOLD.with_alpha(0.8));
                });
            });
            return_button(p, f, "Вернуться", Act::Back, 220.0, Look::Calm);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_ranks_go_up() {
        assert_eq!([0.0, 0.099, 0.10, 0.5, 0.99, 1.0].map(rank), [0, 0, 1, 3, 4, 5]);
        assert!(back(0.0).abs() < 1e-5 && (back(1.0) - 1.0).abs() < 1e-5);
        assert!(goal(&progress_of(Meta::default(), vec![], vec![])).contains("Облучателя"));
        assert_eq!(goal(&progress_of(Meta::default(), Item::all(), (1..=crate::larbador::CELLS).collect())), "Всё главное найдено!");
    }
}
