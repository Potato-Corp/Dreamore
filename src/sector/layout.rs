//! Планировка технического сектора: комнаты и ходы — прямоугольники на одном полу (y = 0
//! в осях сектора), стыкуются краями. Где край одной касается другой, там проём; остальное —
//! стена. Ходить можно только внутри объединения прямоугольников (`walkable`).
//!
//! Схема (север — к −z):
//!
//! ```text
//!   склеп ── альков ─┐
//!                    │
//!   ┌── катакомбы ───┴──── архив ── ход ── охлаждение
//!   │                        │                 │
//! серверная ── ход ── ГЛАВНЫЙ ЗАЛ              генераторная
//!                        │    └─── ход ──── поворот ┘
//!                     коридор
//!                        │
//!                     лифтовая (вход и выход)
//! ```
//! Два кольца (зал → серверная → катакомбы → архив → зал и зал → генераторная → охлаждение →
//! архив → зал), пара тупиков (склеп, альков): не просто цепочка одинаковых комнат.

use bevy::prelude::*;

/// Вид помещения: от него зависят отделка, свод и свет (`build`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    /// Главный зал: высокий, колонны, большие экраны.
    Hall,
    /// Техническая комната: бетон, кабельные лотки, балки.
    Tech,
    /// Служебный ход: низкий потолок, трубы вдоль стен.
    Corridor,
    /// Старый ход-катакомба: каменный сводчатый потолок, ниши.
    Catacomb,
    /// Лифтовая: вход и выход из сектора.
    Lobby,
}

#[derive(Clone, Copy, Debug)]
pub struct Room {
    /// Имя для тестов и отладки.
    #[allow(dead_code)]
    pub name: &'static str,
    pub lo: Vec2,
    pub hi: Vec2,
    /// Высота потолка (у катакомбы — верх свода).
    pub h: f32,
    pub style: Style,
}

const fn room(name: &'static str, x0: f32, z0: f32, x1: f32, z1: f32, h: f32, style: Style) -> Room {
    Room { name, lo: Vec2::new(x0, z0), hi: Vec2::new(x1, z1), h, style }
}

/// Номера важных комнат (индексы в `ROOMS`).
pub const LOBBY: usize = 0;
pub const HALL: usize = 2;

pub const ROOMS: [Room; 17] = [
    room("lobby", -3.0, 26.0, 3.0, 32.0, 3.4, Style::Lobby),
    room("south_corridor", -1.5, 16.0, 1.5, 26.0, 3.0, Style::Corridor),
    room("main_hall", -14.0, -14.0, 14.0, 16.0, 9.0, Style::Hall),
    room("west_corridor", -24.0, -1.5, -14.0, 1.5, 3.0, Style::Corridor),
    room("server_room", -36.0, -9.0, -24.0, 9.0, 4.6, Style::Tech),
    room("east_corridor", 14.0, 4.0, 26.0, 7.0, 3.0, Style::Corridor),
    room("east_bend", 26.0, -2.0, 29.0, 7.0, 3.0, Style::Corridor),
    room("generator_room", 22.0, -16.0, 40.0, -2.0, 6.5, Style::Tech),
    room("north_service", -12.0, -24.0, -9.5, -14.0, 3.0, Style::Corridor),
    room("archive", -14.0, -36.0, 2.0, -24.0, 3.8, Style::Tech),
    room("archive_passage", 2.0, -31.0, 12.0, -29.0, 2.8, Style::Corridor),
    room("cooling_room", 12.0, -36.0, 32.0, -22.0, 4.4, Style::Tech),
    room("cooling_link", 29.0, -22.0, 31.0, -16.0, 3.0, Style::Corridor),
    room("catacomb_east", -29.0, -31.0, -14.0, -29.0, 2.9, Style::Catacomb),
    room("catacomb_west", -31.0, -31.0, -29.0, -9.0, 2.9, Style::Catacomb),
    room("catacomb_alcove", -23.0, -37.0, -21.0, -31.0, 2.8, Style::Catacomb),
    room("crypt", -24.0, -44.0, -18.0, -37.0, 3.5, Style::Catacomb),
];

/// Где игрок появляется после спуска (ноги) и куда смотрит (yaw: 0 — на −z).
pub const ARRIVE: Vec3 = Vec3::new(0.0, 0.0, 29.6);
pub const ARRIVE_YAW: f32 = 0.0;

/// Пульт лифта в лифтовой (E — наверх): точка на стене.
pub const LIFT_PANEL: Vec3 = Vec3::new(1.9, 1.25, 31.9);

/// Внешний вид экрана терминала.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    /// Стол с ЭЛТ-монитором.
    Desk,
    /// Наклонный пульт с широким экраном (центральный в зале).
    Console,
    /// Шкаф-стойка с экраном на высоте глаз.
    Cabinet,
    /// Экран в стене (ниша).
    Wall,
}

#[derive(Clone, Copy, Debug)]
pub struct TermSpot {
    /// Основание на полу.
    pub at: Vec3,
    /// Куда смотрит экран: yaw (0 — экран смотрит на +z, к игроку, стоящему южнее).
    pub yaw: f32,
    pub look: Look,
}

const fn spot(x: f32, z: f32, yaw: f32, look: Look) -> TermSpot {
    TermSpot { at: Vec3::new(x, 0.0, z), yaw, look }
}

use std::f32::consts::FRAC_PI_2;

/// Помост в главном зале под центральным пультом: центр, половины, высота.
pub const DAIS: (Vec2, Vec2, f32) = (Vec2::new(0.0, -2.0), Vec2::new(5.0, 3.2), 0.3);

/// Терминалы: номер в массиве — номер терминала (`terminal::INFO`, сохранение).
pub const TERMINALS: [TermSpot; 6] = [
    // Лифтовая: экран в стене справа от лифта.
    spot(-2.95, 28.5, FRAC_PI_2, Look::Wall),
    // Главный зал: центральный пульт на помосте, лицом к большим экранам (игрок стоит южнее).
    TermSpot { at: Vec3::new(0.0, DAIS.2, -2.0), yaw: 0.0, look: Look::Console },
    // Серверная: стол в конце прохода между стойками.
    spot(-34.6, 0.0, FRAC_PI_2, Look::Desk),
    // Генераторная: пульт-шкаф у северной стены.
    spot(35.0, -15.4, 0.0, Look::Cabinet),
    // Архив: стол у западной стены.
    spot(-12.6, -27.0, FRAC_PI_2, Look::Desk),
    // Склеп: экран в торцевой стене.
    spot(-21.0, -43.95, 0.0, Look::Wall),
];

/// Перед экраном терминала: где стоит игрок, когда читает (для проверок проходимости).
#[cfg_attr(not(test), allow(dead_code))]
pub fn stand_point(t: &TermSpot) -> Vec2 {
    let fwd = Quat::from_rotation_y(t.yaw) * Vec3::Z;
    let d = match t.look {
        Look::Wall => 0.9,
        Look::Console => 1.3,
        _ => 1.1,
    };
    t.at.xz() + fwd.xz() * d
}

const EPS: f32 = 1e-3;

/// Комната, в которой точка (края включительно).
pub fn room_at(l: Vec2) -> Option<usize> {
    ROOMS.iter().position(|r| l.x >= r.lo.x - EPS && l.x <= r.hi.x + EPS && l.y >= r.lo.y - EPS && l.y <= r.hi.y + EPS)
}

/// Тело радиуса `r` в точке `l` целиком внутри сектора (проверка по кругу точек).
pub fn walkable(l: Vec2, r: f32) -> bool {
    if room_at(l).is_none() {
        return false;
    }
    (0..12).all(|k| {
        let a = k as f32 / 12.0 * std::f32::consts::TAU;
        room_at(l + Vec2::new(a.cos(), a.sin()) * r).is_some()
    })
}

/// Рамка всего сектора (по xz).
#[cfg_attr(not(test), allow(dead_code))]
pub fn bounds() -> (Vec2, Vec2) {
    let mut lo = Vec2::splat(f32::MAX);
    let mut hi = Vec2::splat(f32::MIN);
    for r in &ROOMS {
        lo = lo.min(r.lo);
        hi = hi.max(r.hi);
    }
    (lo, hi)
}

/// Высота у стены катакомбы, где начинается свод.
pub const SPRING: f32 = 2.0;

/// Высота потолка комнаты `i` в точке `l` (у катакомбы — по своду поперёк хода).
pub fn ceil_at(i: usize, l: Vec2) -> f32 {
    let r = &ROOMS[i];
    if r.style != Style::Catacomb {
        return r.h;
    }
    let size = r.hi - r.lo;
    // Свод поперёк узкой стороны.
    let t = if size.x <= size.y { (l.x - r.lo.x) / size.x } else { (l.y - r.lo.y) / size.y };
    let s = (t.clamp(0.0, 1.0) * std::f32::consts::PI).sin();
    SPRING + (r.h - SPRING) * s.max(0.0).sqrt()
}

/// Дверной проём между ходом и комнатой: край от `a` до `b` (на полу), высота, куда
/// открываются створки (в комнату, не в узкий ход).
#[derive(Clone, Copy, Debug)]
pub struct Doorway {
    pub a: Vec2,
    pub b: Vec2,
    pub h: f32,
    pub swing: Vec2,
}

/// Двери: где служебный ход (или лифтовая) стыкуется с комнатой. Каменные арки катакомб и
/// стыки ходов между собой — без дверей.
pub fn doorways() -> Vec<Doorway> {
    let mut out = Vec::new();
    for (i, a) in ROOMS.iter().enumerate() {
        for b in &ROOMS[i + 1..] {
            let (cor, room) = match (a.style, b.style) {
                (Style::Corridor, Style::Hall | Style::Tech | Style::Lobby) => (a, b),
                (Style::Hall | Style::Tech | Style::Lobby, Style::Corridor) => (b, a),
                _ => continue,
            };
            let lo = cor.lo.max(room.lo);
            let hi = cor.hi.min(room.hi);
            let ov = hi - lo;
            let c = (room.lo + room.hi) * 0.5;
            if ov.x.abs() <= EPS && ov.y > 0.5 {
                // Общий край вдоль z (x = lo.x).
                let swing = Vec2::new((c.x - lo.x).signum(), 0.0);
                out.push(Doorway { a: Vec2::new(lo.x, lo.y), b: Vec2::new(lo.x, hi.y), h: cor.h.min(room.h), swing });
            } else if ov.y.abs() <= EPS && ov.x > 0.5 {
                let swing = Vec2::new(0.0, (c.y - lo.y).signum());
                out.push(Doorway { a: Vec2::new(lo.x, lo.y), b: Vec2::new(hi.x, lo.y), h: cor.h.min(room.h), swing });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Комнаты не налезают друг на друга (только касаются краями).
    #[test]
    fn rooms_do_not_overlap() {
        for (i, a) in ROOMS.iter().enumerate() {
            for b in &ROOMS[i + 1..] {
                let ov = a.hi.min(b.hi) - a.lo.max(b.lo);
                assert!(ov.x <= EPS || ov.y <= EPS, "{} и {} налезают", a.name, b.name);
            }
        }
    }

    /// Каждая комната касается хотя бы одной другой проёмом шире тела.
    #[test]
    fn every_room_has_a_doorway() {
        for (i, a) in ROOMS.iter().enumerate() {
            let ok = ROOMS.iter().enumerate().any(|(j, b)| {
                if i == j {
                    return false;
                }
                let ov = a.hi.min(b.hi) - a.lo.max(b.lo);
                (ov.x.abs() <= EPS && ov.y >= 1.5) || (ov.y.abs() <= EPS && ov.x >= 1.5)
            });
            assert!(ok, "{} без проёма", a.name);
        }
    }

    #[test]
    fn arrival_and_terminals_are_inside() {
        assert!(walkable(ARRIVE.xz(), 0.4));
        for t in &TERMINALS {
            assert!(room_at(t.at.xz()).is_some(), "терминал {:?} вне сектора", t.at);
            assert!(walkable(stand_point(t), 0.4), "к терминалу {:?} не подойти", t.at);
        }
        assert!(room_at(LIFT_PANEL.xz()).is_some());
    }

    /// Двери есть, и ни одна не шире 3 м и не ниже 2,5 м.
    #[test]
    fn doorways_found() {
        let d = doorways();
        assert!(d.len() >= 10, "дверей {}", d.len());
        for w in &d {
            let len = w.a.distance(w.b);
            assert!((1.5..=3.01).contains(&len) && w.h >= 2.5, "{w:?}");
        }
    }
}
