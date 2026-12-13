//! Мягкие столкновения игроков (Prerelease 4.2, этап 3).
//!
//! Каждый толкает только своего игрока: от фигур других (там, где они видны, `Peer::pose`) идёт
//! скорость отталкивания `player::Shove`, растущая с глубиной захода друг в друга. Движение
//! (`player::movement`) прибавляет её к своей и пропускает через обычные столкновения, поэтому в
//! стену толчок не вдавит. Другой игрок у себя считает то же самое от нашей фигуры — расходятся оба,
//! по сети ничего нового не идёт.
//!
//! Мягко, а не стеной: толчок слабее ходьбы, поэтому можно протиснуться мимо, а стоящие рядом
//! плавно расходятся. Толчок сглажен по времени — без дрожи от рывков сети.

use super::Peers;
use bevy::prelude::*;

pub struct PushPlugin;

impl Plugin for PushPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, shove.after(super::tick).before(crate::player::PlayerSystems::Move));
    }
}

/// Ближе этого (по горизонтали, м) фигуры уже касаются: тело около 0,3 м в радиусе у каждого.
pub const TOUCH: f32 = 0.7;
/// Скорость толчка на метр захода (1/с) и предел (м/с; ходьба около 4,3).
const STIFF: f32 = 9.0;
const MAX: f32 = 2.2;
/// Толкают только фигуры примерно на той же высоте (м между ступнями).
const TALL: f32 = 1.6;

/// Толчок своему игроку в точке `me` от игроков в `others` (ступни), м/с, только по горизонтали.
pub fn push_from(me: Vec3, others: &[(u32, Vec3)], my_id: u32) -> Vec3 {
    let mut sum = Vec2::ZERO;
    for (id, o) in others {
        if (o.y - me.y).abs() > TALL {
            continue;
        }
        let d = me.xz() - o.xz();
        let dist = d.length();
        if dist >= TOUCH {
            continue;
        }
        // Стоят точно в одной точке — расходятся в разные стороны по номерам, а не никуда.
        let dir = if dist > 1e-3 {
            d / dist
        } else {
            let (lo, hi) = (my_id.min(*id), my_id.max(*id));
            let a = (lo.wrapping_mul(2_654_435_761) ^ hi.wrapping_mul(40_503)) as f32 * 0.001 + if my_id < *id { 0.0 } else { std::f32::consts::PI };
            Vec2::from_angle(a)
        };
        // Глубже — сильнее, с мягким началом на краю касания.
        let depth = (TOUCH - dist) / TOUCH;
        sum += dir * STIFF * TOUCH * depth * depth.sqrt();
    }
    let sum = sum.clamp_length_max(MAX);
    Vec3::new(sum.x, 0.0, sum.y)
}

#[allow(clippy::type_complexity)]
fn shove(
    peers: Res<Peers>,
    time: Res<Time<Real>>,
    (rules, death): (Res<crate::rules::Rules>, Res<crate::death_system::DeathState>),
    player: Query<&Transform, With<crate::player::Player>>,
    mut out: ResMut<crate::player::Shove>,
) {
    let now = time.elapsed_secs_f64();
    let want = match (player.single(), peers.me) {
        (Ok(tf), Some(me)) if !rules.spectator() && death.alive() => {
            let others: Vec<(u32, Vec3)> = peers.others().filter_map(|(id, p)| Some((id, Vec3::from(p.pose(now).filter(|q| !q.dead)?.pos)))).collect();
            push_from(tf.translation, &others, me)
        }
        _ => Vec3::ZERO,
    };
    // Плавно: рывок сети не дёргает своего игрока.
    let k = 1.0 - (-12.0 * time.delta_secs()).exp();
    let next = out.0.lerp(want, k);
    let next = if next.length_squared() < 1e-6 { Vec3::ZERO } else { next };
    if out.0 != next {
        out.0 = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_push_apart() {
        let me = Vec3::ZERO;
        // Далеко или на другом этаже — ничего.
        assert_eq!(push_from(me, &[(1, Vec3::new(1.0, 0.0, 0.0))], 0), Vec3::ZERO);
        assert_eq!(push_from(me, &[(1, Vec3::new(0.2, 3.0, 0.0))], 0), Vec3::ZERO);
        // Ближе — толкает прочь, сильнее с глубиной, но не сильнее предела и слабее ходьбы.
        let near = push_from(me, &[(1, Vec3::new(0.5, 0.0, 0.0))], 0);
        let deep = push_from(me, &[(1, Vec3::new(0.2, 0.0, 0.0))], 0);
        assert!(near.x < 0.0 && deep.x < near.x, "{near} {deep}");
        assert!(deep.length() <= MAX + 1e-4 && MAX < 4.3);
        assert_eq!(near.y, 0.0);
        // На краю касания почти ноль — без рывка.
        assert!(push_from(me, &[(1, Vec3::new(TOUCH - 0.01, 0.0, 0.0))], 0).length() < 0.05);
        // В одной точке двое расходятся в противоположные стороны.
        let a = push_from(me, &[(1, me)], 0);
        let b = push_from(me, &[(0, me)], 1);
        assert!(a.length() > 1.0 && a.dot(b) < -0.9 * a.length() * b.length(), "{a} {b}");
        // Между двумя с боков — толчки гасят друг друга.
        let mid = push_from(me, &[(1, Vec3::new(0.4, 0.0, 0.0)), (2, Vec3::new(-0.4, 0.0, 0.0))], 0);
        assert!(mid.length() < 1e-4);
    }
}
