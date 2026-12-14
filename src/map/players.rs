//! Другие игроки сети на миникарте и карте мира: значок головы их цвета.
//!
//! - Положение — `Peer::pose(now)` каждый кадр: уже сглаженное между пакетами, метка едет плавно.
//! - Видимость по расстоянию от себя (по горизонтали) — одна функция `keep` для обеих карт, с запасом
//!   на скрытие, чтобы метка не мигала у границы. Радиус: миникарта — сколько она показывает
//!   (половина стороны в метрах), карта мира — `WORLD_SHOW`.
//! - Только игроки на том же слое (поверхность или этаж шахты), что и показанный вид.
//! - Значки пересоздаются, когда меняется состав игроков или размер значка; места — каждый кадр.

use super::data::Layer;
use crate::net::Peers;
use crate::net::playerlist::spawn_head_icon;
use std::collections::HashMap;
use bevy::prelude::*;

/// Карта мира показывает игроков ближе 600 м: это примерно треть мира (3,3 км) и далеко за дальностью
/// прорисовки, то есть «где-то рядом, можно дойти за минуту-две», но не весь мир насквозь.
pub const WORLD_SHOW: f32 = 600.0;
/// Сторона значка головы, пикселей рисунка карты (метки-флажки — 13).
pub const HEAD: f32 = 10.0;

/// Запас на скрытие: 10 % радиуса, от 2 до 20 м (у карты мира ровно 20 м).
pub fn margin(radius: f32) -> f32 {
    (radius * 0.1).clamp(2.0, 20.0)
}

/// Виден ли игрок на `dist` метров: появляется ближе `radius`, пропадает дальше `radius + margin`.
/// Между ними остаётся как был (`was`) — у границы метка не мигает.
pub fn keep(was: bool, dist: f32, radius: f32) -> bool {
    if was { dist <= radius + margin(radius) } else { dist < radius }
}

/// Другой игрок для карты: номер и положение в этот кадр (цвет задаётся при создании значка).
pub struct Mark {
    pub id: u32,
    pub pos: Vec3,
}

/// Игроки на слое `layer`, видимые с учётом запаса; `shown` хранит, кто был виден (по номеру).
pub fn visible(peers: &Peers, now: f64, me: Vec3, layer: Layer, radius: f32, shown: &mut HashMap<u32, bool>) -> Vec<Mark> {
    let mut out = Vec::new();
    let mut next = HashMap::new();
    for (id, p) in peers.others() {
        let Some(pose) = p.pose(now) else {
            continue;
        };
        let pos = Vec3::from(pose.pos);
        let was = shown.get(&id).copied().unwrap_or(false);
        let on = Layer::at(pos) == layer && keep(was, pos.xz().distance(me.xz()), radius);
        next.insert(id, on);
        if on {
            out.push(Mark { id, pos });
        }
    }
    *shown = next;
    out
}

/// Состав значков: (номер, ник, цвет) и сторона в точках. Сменился — значки пересоздаются.
pub type Roster = (Vec<(u32, String, Color)>, u32);

pub fn roster(peers: &Peers, side: f32) -> Roster {
    (peers.others().map(|(id, p)| (id, p.nick.clone(), p.look().color())).collect(), side.to_bits())
}

/// Значок игрока `id`: обёртка с абсолютным местом (компонент `C`), внутри голова.
pub fn spawn_head<C: Component>(parent: &mut ChildSpawnerCommands, tag: C, color: Color, side: f32) {
    parent
        .spawn((
            tag,
            Node { position_type: PositionType::Absolute, width: Val::Px(side), height: Val::Px(side), ..default() },
            ZIndex(2),
            Pickable::IGNORE,
            Visibility::Hidden,
        ))
        .with_children(|h| spawn_head_icon(h, color, side));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn players_hide_with_margin() {
        let r = WORLD_SHOW;
        // Появляется только ближе радиуса.
        assert!(keep(false, r - 1.0, r));
        assert!(!keep(false, r + 1.0, r));
        // Уже видимый держится до радиуса с запасом.
        assert!(keep(true, r + 19.0, r));
        assert!(!keep(true, r + 21.0, r));
        // Ходит туда-сюда у границы — не мигает.
        let mut on = false;
        let mut flips = 0;
        for i in 0..200 {
            let d = r + (i as f32 * 0.7).sin() * 8.0;
            let now = keep(on, d, r);
            flips += (now != on) as i32;
            on = now;
        }
        assert!(flips <= 1, "мигает: {flips}");
    }

    #[test]
    fn margin_scales_with_radius() {
        assert_eq!(margin(WORLD_SHOW), 20.0);
        assert_eq!(margin(16.0), 2.0);
        assert!((margin(64.0) - 6.4).abs() < 1e-4);
    }
}
