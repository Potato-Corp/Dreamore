//! Бросок Кевина (этап 4): чистая логика полёта и попаданий, тесты ниже. Системы — в `mod.rs`.
//!
//! Фазы: Approach (под песком к точке B) → Rise (из песка к вершине) → Fall (с вершины вниз на T) →
//! Dive (нырок дальше по ходу, тело уходит за головой). Одна сплошная дуга, как прыжок кита: вершина
//! между B и игроком (`APEX_SHARE`), в ней Кевин не останавливается, а летит вбок и сам переваливается
//! носом вниз (голова смотрит по скорости). Все отрезки пути — кривые Эрмита: начало каждого
//! берёт положение и скорость конца прошлого, поэтому рывков и разворотов нет.
//! До вершины вершина перенацеливается на игрока (кривая перестраивается из текущей точки и
//! скорости). В вершине T захватывается: позиция игрока + упреждение 0,35 с (не больше 3 м), дальше
//! T не двигается. От захвата до удара не меньше `REACTION_MIN`.

use super::tuning as k;
use crate::world::terrain;
use bevy::prelude::*;

/// Кубическая кривая Эрмита по времени: из `p0` со скоростью `v0` в `p1` со скоростью `v1` за `dur` с.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hermite {
    pub p0: Vec3,
    pub v0: Vec3,
    pub p1: Vec3,
    pub v1: Vec3,
    pub dur: f32,
}

impl Hermite {
    pub fn pos(&self, t: f32) -> Vec3 {
        let s = (t / self.dur).clamp(0.0, 1.0);
        let (s2, s3) = (s * s, s * s * s);
        self.p0 * (2.0 * s3 - 3.0 * s2 + 1.0) + self.v0 * self.dur * (s3 - 2.0 * s2 + s) + self.p1 * (3.0 * s2 - 2.0 * s3) + self.v1 * self.dur * (s3 - s2)
    }

    pub fn vel(&self, t: f32) -> Vec3 {
        let s = (t / self.dur).clamp(0.0, 1.0);
        let s2 = s * s;
        (self.p0 * (6.0 * s2 - 6.0 * s) + self.p1 * (6.0 * s - 6.0 * s2)) / self.dur + self.v0 * (3.0 * s2 - 4.0 * s + 1.0) + self.v1 * (3.0 * s2 - 2.0 * s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Approach,
    Rise,
    Fall,
    Dive,
}

/// Что случилось за шаг.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Events {
    /// Голова вышла из песка в B.
    pub breach: bool,
    /// Вершина: T захвачена, пасть раскрывается.
    pub lock: bool,
    /// Удар в T (кадр удара).
    pub impact: bool,
    /// Нырок закончен: дальше Кевин снова плывёт сам (остывание).
    pub done: bool,
}

#[derive(Clone, Debug)]
pub struct Attack {
    pub phase: Phase,
    /// Время в фазе (для Rise — на текущей кривой).
    pub t: f32,
    pub curve: Hermite,
    /// Точка выныривания на песке.
    pub b: Vec3,
    /// Вершина дуги (до захвата — текущая цель).
    pub apex: Vec3,
    /// Точка удара, захвачена в вершине и больше не меняется.
    pub target: Option<Vec3>,
    pub pos: Vec3,
    pub vel: Vec3,
    /// Куда смотрит голова.
    pub dir: Vec3,
    /// Раскрытие пасти 0..1.
    pub mouth: f32,
    /// Сколько всего идёт бросок, с; когда захвачена T и когда удар.
    pub clock: f32,
    pub lock_at: f32,
    pub impact_at: f32,
    /// Дальний показ: летит не на игрока, а в эту точку и никого не ранит.
    pub ambient: Option<Vec3>,
    reaim: f32,
    /// Куда целится вершина (игрок на момент последнего перенацеливания).
    goal: Vec3,
    fall_from: Vec3,
    /// Путь по горизонтали при падении (y = 0): от вершины к T со скоростью вершины.
    fall_xz: Hermite,
    pub fall_dur: f32,
    dive_dir: Vec2,
}

/// Высота вершины над песком: ближе B к игроку — ниже.
pub fn apex_height(b_dist: f32) -> f32 {
    let t = ((b_dist - k::BREACH_DIST.0) / (k::BREACH_DIST.1 - k::BREACH_DIST.0)).clamp(0.0, 1.0);
    k::APEX_HEIGHT.0 + t * (k::APEX_HEIGHT.1 - k::APEX_HEIGHT.0)
}

/// Пролёт вниз за `t` с от покоя: разгон `FALL_ACCEL` до `FALL_MAX_SPEED`, дальше ровно.
pub fn fall_drop(t: f32) -> f32 {
    let tc = k::FALL_MAX_SPEED / k::FALL_ACCEL;
    if t <= tc { 0.5 * k::FALL_ACCEL * t * t } else { 0.5 * k::FALL_ACCEL * tc * tc + k::FALL_MAX_SPEED * (t - tc) }
}

/// Сколько падать с высоты `h`.
pub fn fall_time(h: f32) -> f32 {
    let tc = k::FALL_MAX_SPEED / k::FALL_ACCEL;
    let dc = 0.5 * k::FALL_ACCEL * tc * tc;
    let h = h.max(0.5);
    if h <= dc { (2.0 * h / k::FALL_ACCEL).sqrt() } else { tc + (h - dc) / k::FALL_MAX_SPEED }
}

fn fall_speed(t: f32) -> f32 {
    (k::FALL_ACCEL * t).min(k::FALL_MAX_SPEED)
}



/// Направление головы по скорости; почти отвесно — курс берём прежний (иначе голова крутится).
fn facing(vel: Vec3, prev: Vec3) -> Vec3 {
    let l = vel.length();
    if l < 0.5 {
        return prev;
    }
    (vel / l).lerp(prev, (1.0 - l / 4.0).clamp(0.0, 1.0)).normalize_or(prev)
}

/// Захваченная цель: игрок + упреждение, на песке.
pub fn lock_target(player: Vec3, player_vel: Vec3) -> Vec3 {
    let lead = (player_vel.xz() * k::LEAD_SECS).clamp_length_max(k::LEAD_MAX);
    let p = player.xz() + lead;
    Vec3::new(p.x, terrain::surface_y(p.x, p.y), p.y)
}

impl Attack {
    /// Начать бросок: голова сейчас в `head` со скоростью `head_vel`, выныривает в `b` (на песке),
    /// игрок в `player`.
    pub fn new(head: Vec3, head_vel: Vec3, b: Vec2, player: Vec3) -> Self {
        let b = Vec3::new(b.x, terrain::surface_y(b.x, b.y), b.y);
        let apex = Self::aim(b, player);
        let vb = Self::breach_vel(b, apex);
        let v0 = if head_vel.length() < 1.0 { (b - head).normalize_or(Vec3::Y) * k::APPROACH_SPEED } else { head_vel };
        let chord = head.distance(b);
        let avg = ((v0.length() + vb.length()) * 0.5).max(k::APPROACH_SPEED);
        let curve = Hermite { p0: head, v0, p1: b, v1: vb, dur: (chord * 1.15 / avg).max(0.5) };
        Self {
            phase: Phase::Approach,
            t: 0.0,
            curve,
            b,
            apex,
            target: None,
            pos: head,
            vel: v0,
            dir: v0.normalize_or(Vec3::Z),
            mouth: 0.0,
            clock: 0.0,
            lock_at: 0.0,
            impact_at: 0.0,
            ambient: None,
            reaim: 0.0,
            goal: player,
            fall_from: Vec3::ZERO,
            fall_xz: Hermite { p0: Vec3::ZERO, v0: Vec3::ZERO, p1: Vec3::ZERO, v1: Vec3::ZERO, dur: 1.0 },
            fall_dur: 1.0,
            dive_dir: (player.xz() - b.xz()).normalize_or(Vec2::Y),
        }
    }

    /// Вершина между B и игроком; высота по расстоянию от B.
    fn aim(b: Vec3, player: Vec3) -> Vec3 {
        let ground = terrain::surface_y(player.x, player.z);
        let xz = b.xz().lerp(player.xz(), k::APEX_SHARE);
        Vec3::new(xz.x, ground.max(b.y) + apex_height(b.xz().distance(player.xz())), xz.y)
    }

    /// Скорость выныривания: к вершине, но круче вверх.
    /// Скорость выныривания: по касательной к параболе B → вершина (наклонно, а не столбом).
    fn breach_vel(b: Vec3, apex: Vec3) -> Vec3 {
        let flat = apex.xz() - b.xz();
        let half = flat.length().max(4.0);
        let d = flat.normalize_or(Vec2::Y);
        let slope = 2.0 * (apex.y - b.y).max(1.0) / half;
        Vec3::new(d.x, slope, d.y).normalize() * k::BREACH_SPEED
    }

    /// Скорость в вершине: только вбок, такая, чтобы за время падения долететь до игрока.
    fn apex_vel(&self) -> Vec3 {
        let ground = terrain::surface_y(self.goal.x, self.goal.z);
        let d = (self.goal.xz() - self.apex.xz()) / fall_time(self.apex.y - ground);
        Vec3::new(d.x, 0.0, d.y)
    }

    fn rise_curve(&self, from: Vec3, vel: Vec3) -> Hermite {
        Hermite { p0: from, v0: vel, p1: self.apex, v1: self.apex_vel(), dur: (from.distance(self.apex) / k::RISE_AVG_SPEED).max(0.4) }
    }

    /// Шаг броска. `player`, `player_vel` — где игрок сейчас (до вершины он ещё влияет на дугу).
    pub fn step(&mut self, player: Vec3, player_vel: Vec3, dt: f32) -> Events {
        let mut ev = Events::default();
        self.clock += dt;
        self.t += dt;
        match self.phase {
            Phase::Approach => {
                let c = self.curve;
                let s = self.t / c.dur;
                let mut p = c.pos(self.t);
                // Под песком до самого конца (рельеф между точками может подняться выше кривой).
                let margin = 2.0 * ((1.0 - s) / 0.15).clamp(0.0, 1.0);
                p.y = p.y.min(terrain::surface_y(p.x, p.z) - margin);
                self.pos = p;
                self.vel = c.vel(self.t);
                self.dir = facing(self.vel, self.dir);
                if self.t >= c.dur {
                    ev.breach = true;
                    self.phase = Phase::Rise;
                    self.t -= c.dur;
                    self.goal = player;
                    self.apex = Self::aim(self.b, player);
                    self.curve = self.rise_curve(self.b, c.v1);
                    self.pos = self.curve.pos(self.t);
                    self.vel = self.curve.vel(self.t);
                }
            }
            Phase::Rise => {
                // Перенацелиться на игрока: новая кривая из текущей точки и скорости (без рывка).
                self.reaim += dt;
                let left = self.curve.dur - self.t;
                if self.reaim >= 1.0 / k::REAIM_HZ && left > 0.35 {
                    self.reaim = 0.0;
                    let new_apex = Self::aim(self.b, player);
                    if new_apex.distance(self.apex) > 0.05 {
                        let (p, v) = (self.curve.pos(self.t), self.curve.vel(self.t));
                        self.apex = new_apex;
                        self.goal = player;
                        let mut c = self.rise_curve(p, v);
                        c.dur = c.dur.min(left.max(0.35) * 1.2).max(left * 0.8);
                        self.curve = c;
                        self.t = 0.0;
                    }
                }
                self.pos = self.curve.pos(self.t);
                self.vel = self.curve.vel(self.t);
                self.dir = facing(self.vel, self.dir);
                self.mouth += (k::MOUTH_RISE - self.mouth).clamp(-2.0 * dt, 2.0 * dt);
                if self.t >= self.curve.dur {
                    // Вершина: захват цели, без остановки дальше вниз по дуге.
                    ev.lock = true;
                    self.phase = Phase::Fall;
                    self.t -= self.curve.dur;
                    self.lock_at = self.clock;
                    let t = lock_target(player, player_vel);
                    self.target = Some(t);
                    self.fall_from = self.curve.p1;
                    self.fall_dur = fall_time(self.fall_from.y - t.y);
                    let v = Vec3::new(self.curve.v1.x, 0.0, self.curve.v1.z);
                    let from = Vec3::new(self.fall_from.x, 0.0, self.fall_from.z);
                    let to = Vec3::new(t.x, 0.0, t.z);
                    // В конце летит туда же, куда в среднем: так дуга не виляет, если T сдвинулась.
                    let end_v = (to - from) / self.fall_dur;
                    self.fall_xz = Hermite { p0: from, v0: v, p1: to, v1: end_v, dur: self.fall_dur };
                    self.dive_dir = end_v.xz().normalize_or((t.xz() - self.b.xz()).normalize_or(self.dive_dir));
                    self.pos = self.fall_from;
                    self.vel = v;
                }
            }
            Phase::Fall => {
                let tgt = self.target.unwrap_or(self.fall_from);
                let t = self.t.min(self.fall_dur);
                let xz = self.fall_xz.pos(t);
                let y = (self.fall_from.y - fall_drop(t)).max(tgt.y);
                self.pos = Vec3::new(xz.x, y, xz.z);
                let hv = self.fall_xz.vel(t);
                self.vel = Vec3::new(hv.x, -fall_speed(t), hv.z);
                // Голова по скорости: в вершине смотрит вбок и сама переваливается вниз.
                self.dir = facing(self.vel, self.dir);
                self.mouth += (1.0 - self.mouth).clamp(0.0, dt / k::MOUTH_OPEN_SECS);
                if self.t >= self.fall_dur {
                    ev.impact = true;
                    self.impact_at = self.clock;
                    self.phase = Phase::Dive;
                    let over = self.t - self.fall_dur;
                    self.t = over;
                    self.pos = tgt;
                    let v_in = self.vel;
                    let d = self.dive_dir;
                    let end = tgt.xz() + d * k::DIVE_AHEAD;
                    let end = super::ai::leash(end);
                    let p1 = Vec3::new(end.x, terrain::surface_y(end.x, end.y) - k::DIVE_DEPTH, end.y);
                    let v1 = Vec3::new(d.x, 0.0, d.y) * k::DIVE_SPEED;
                    self.curve = Hermite { p0: tgt, v0: v_in, p1, v1, dur: (tgt.distance(p1) * 2.0 / (v_in.length() + k::DIVE_SPEED)).max(0.6) };
                    self.pos = self.curve.pos(over);
                    self.vel = self.curve.vel(over);
                }
            }
            Phase::Dive => {
                // Челюсти захлопываются, голова уходит в песок.
                let snap = (self.t / k::SNAP_SECS).clamp(0.0, 1.0);
                self.mouth = self.mouth.min(1.0 - snap);
                let mut p = self.curve.pos(self.t);
                // Под песок плавно: запас растёт с 0 до 0,5 м, иначе на склоне голова прыгает вниз.
                p.y = p.y.min(terrain::surface_y(p.x, p.z) - 0.5 * (self.t / 0.2).clamp(0.0, 1.0));
                self.pos = p;
                self.vel = self.curve.vel(self.t);
                self.dir = facing(self.vel, self.dir);
                if self.t >= self.curve.dur {
                    ev.done = true;
                }
            }
        }
        ev
    }

    /// Центр шара пасти (чуть впереди воротника).
    pub fn mouth_center(&self) -> Vec3 {
        self.pos + self.dir * 1.5
    }

    /// Доля падения 0..1 (для тени).
    pub fn fall_progress(&self) -> Option<f32> {
        match self.phase {
            Phase::Fall => Some((self.t / self.fall_dur).clamp(0.0, 1.0)),
            _ => None,
        }
    }
}

/// Чем кончился удар для игрока (ноги в `feet`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Kill,
    /// Отброс (скорость) и урон в долях здоровья.
    Near { push: Vec3, hurt: f32 },
    Miss,
}

/// Расстояние от точки до капсулы игрока (ось от ног до глаз).
fn capsule_dist(p: Vec3, feet: Vec3) -> f32 {
    let a = feet + Vec3::Y * k::PLAYER_RADIUS;
    let b = feet + Vec3::Y * (k::PLAYER_HEIGHT - k::PLAYER_RADIUS).max(k::PLAYER_RADIUS);
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
    p.distance(a + ab * t) - k::PLAYER_RADIUS
}

/// Шар пасти задел капсулу игрока.
pub fn mouth_hits(center: Vec3, feet: Vec3) -> bool {
    capsule_dist(center, feet) < k::MOUTH_KILL_RADIUS
}

/// Удар в T: убит, отброшен или мимо.
pub fn impact_hit(t: Vec3, feet: Vec3) -> Hit {
    let d = t.xz().distance(feet.xz());
    let high = feet.y - terrain::surface_y(feet.x, feet.z);
    if high >= k::KILL_MAX_HEIGHT {
        return Hit::Miss;
    }
    if d <= k::KILL_RADIUS {
        return Hit::Kill;
    }
    if d >= k::NEAR_RADIUS {
        return Hit::Miss;
    }
    let f = 1.0 - (d - k::KILL_RADIUS) / (k::NEAR_RADIUS - k::KILL_RADIUS);
    let away = (feet.xz() - t.xz()).normalize_or(Vec2::X) * k::NEAR_PUSH * f;
    let hurt = if d <= k::NEAR_HURT_RADIUS { k::NEAR_HURT_SHARE } else { 0.0 };
    Hit::Near { push: Vec3::new(away.x, k::NEAR_LIFT * f, away.y), hurt }
}

/// Касание тела: сегмент (центр, радиус) задел игрока — куда толкать.
pub fn body_touch(center: Vec3, radius: f32, feet: Vec3) -> Option<Vec3> {
    if capsule_dist(center, feet) >= radius {
        return None;
    }
    let away = (feet.xz() - center.xz()).normalize_or(Vec2::X);
    Some(Vec3::new(away.x, 0.3, away.y).normalize() * k::BODY_PUSH)
}

/// Выбрать точку выныривания B: 20–30 м от игрока, на песке в зоне, не у построек; чаще сзади или
/// сбоку (`behind` — бросок выпал «сзади»). Из подходящих — ближайшая к голове (короче подход).
pub fn pick_breach(player: Vec3, facing: Vec2, head: Vec3, behind: bool, dist: f32, ok: impl Fn(Vec2) -> bool) -> Option<Vec2> {
    let side = k::BREACH_SIDE_DEG.to_radians().cos();
    let mut best: Option<(f32, Vec2)> = None;
    let mut any: Option<(f32, Vec2)> = None;
    for i in 0..24 {
        let a = i as f32 / 24.0 * std::f32::consts::TAU;
        let dir = Vec2::from_angle(a);
        let p = player.xz() + dir * dist;
        if !ok(p) {
            continue;
        }
        let d = p.distance(head.xz());
        let is_behind = dir.dot(facing) < side;
        if is_behind == behind && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, p));
        }
        if any.is_none_or(|(bd, _)| d < bd) {
            any = Some((d, p));
        }
    }
    best.or(any).map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dunes::zone;

    fn setup() -> (Vec3, Attack) {
        let p = zone::dunes_point(Vec3::ZERO);
        let p = Vec3::new(p.x, terrain::surface_y(p.x, p.z), p.z);
        let head = p + Vec3::new(18.0, -6.0, 0.0);
        let a = Attack::new(head, Vec3::new(0.0, 0.0, 10.0), p.xz() + Vec2::new(-25.0, 3.0), p);
        (p, a)
    }

    /// Прогнать бросок; игрок бежит со скоростью `vel`. Вернуть все позиции головы.
    fn simulate(a: &mut Attack, mut player: Vec3, vel: Vec3, dt: f32) -> (Vec<(Phase, Vec3)>, Vec<Events>) {
        let mut out = vec![(a.phase, a.pos)];
        let mut evs = Vec::new();
        for _ in 0..(30.0 / dt) as usize {
            player += vel * dt;
            player.y = terrain::surface_y(player.x, player.z);
            let e = a.step(player, vel, dt);
            out.push((a.phase, a.pos));
            evs.push(e);
            if e.done {
                break;
            }
        }
        (out, evs)
    }

    #[test]
    fn hermite_hits_its_ends() {
        let h = Hermite { p0: Vec3::ZERO, v0: Vec3::X * 5.0, p1: Vec3::new(10.0, 4.0, 0.0), v1: Vec3::Y * 3.0, dur: 2.0 };
        assert!(h.pos(0.0).distance(h.p0) < 1e-5 && h.pos(2.0).distance(h.p1) < 1e-5);
        assert!(h.vel(0.0).distance(h.v0) < 1e-4 && h.vel(2.0).distance(h.v1) < 1e-4);
    }

    #[test]
    fn arc_is_velocity_continuous() {
        let (p, mut a) = setup();
        let dt = 1.0 / 144.0;
        let (pts, _) = simulate(&mut a, p, Vec3::new(3.0, 0.0, 2.0), dt);
        let mut flips = 0;
        for w in pts.windows(3) {
            let (d0, d1) = (w[1].1 - w[0].1, w[2].1 - w[1].1);
            assert!(d1.length() < 0.5, "скачок {:.3} м в фазе {:?}: {:?} {:?} {:?}", d1.length(), w[2].0, w[0], w[1], w[2]);
            // Дуга сплошная: резких разворотов (> 60° за кадр) нет нигде, и в вершине тоже.
            if d0.length() > 1e-3 && d1.length() > 1e-3 && d0.normalize().dot(d1.normalize()) < 0.5 {
                flips += 1;
            }
        }
        assert_eq!(flips, 0, "разворотов {flips}");
        assert!(pts.iter().any(|(ph, _)| *ph == Phase::Dive));
    }

    #[test]
    fn approach_stays_under_the_sand() {
        let (p, mut a) = setup();
        let dt = 1.0 / 60.0;
        while a.phase == Phase::Approach {
            a.step(p, Vec3::ZERO, dt);
            if a.phase == Phase::Approach {
                assert!(a.pos.y <= terrain::surface_y(a.pos.x, a.pos.z) + 1e-3);
            }
        }
    }

    #[test]
    fn target_locks_at_apex_and_never_moves() {
        let (p, mut a) = setup();
        let dt = 1.0 / 144.0;
        let mut player = p;
        let vel = Vec3::new(5.0, 0.0, -1.0);
        let mut locked = None;
        let mut max_y = f32::MIN;
        for _ in 0..(30.0 / dt) as usize {
            player += vel * dt;
            let e = a.step(player, vel, dt);
            if a.phase == Phase::Rise {
                max_y = max_y.max(a.pos.y);
                assert!(a.target.is_none());
            }
            if e.lock {
                locked = a.target;
                // Захват — в вершине: выше головы на подъёме не было.
                assert!(a.pos.y >= max_y - 0.05);
                let want = lock_target(player, vel);
                assert!(locked.unwrap().distance(want) < 1e-3);
            }
            if let Some(t) = locked {
                assert_eq!(a.target, Some(t), "T сдвинулась");
            }
            if e.done {
                break;
            }
        }
        assert!(locked.is_some());
    }

    #[test]
    fn reaction_window_is_long_enough_for_all_tuning() {
        for i in 0..=10 {
            let d = k::BREACH_DIST.0 + (k::BREACH_DIST.1 - k::BREACH_DIST.0) * i as f32 / 10.0;
            // Вершина может оказаться ниже из-за рельефа: берём с запасом 6 м.
            let h = apex_height(d) - 6.0;
            assert!(fall_time(h) >= k::REACTION_MIN, "d {d}: {}", fall_time(h));
        }
        let (p, mut a) = setup();
        let (_, evs) = simulate(&mut a, p, Vec3::new(4.0, 0.0, 0.0), 1.0 / 144.0);
        assert!(evs.iter().any(|e| e.impact));
        assert!(a.impact_at - a.lock_at >= k::REACTION_MIN, "{}", a.impact_at - a.lock_at);
    }

    #[test]
    fn fall_speed_is_capped() {
        assert!((fall_drop(fall_time(30.0)) - 30.0).abs() < 1e-3);
        assert!(fall_speed(10.0) <= k::FALL_MAX_SPEED);
    }

    #[test]
    fn kill_radius_is_exact() {
        let t = zone::dunes_point(Vec3::ZERO);
        let t = Vec3::new(t.x, terrain::surface_y(t.x, t.z), t.z);
        let at = |d: f32| {
            let p = t + Vec3::X * d;
            Vec3::new(p.x, terrain::surface_y(p.x, p.z), p.z)
        };
        assert_eq!(impact_hit(t, at(k::KILL_RADIUS)), Hit::Kill);
        assert_ne!(impact_hit(t, at(k::KILL_RADIUS + 0.1)), Hit::Kill);
        // Высоко над песком (на 8 м) — не убивает.
        assert_eq!(impact_hit(t, at(1.0) + Vec3::Y * 8.5), Hit::Miss);
    }

    #[test]
    fn mouth_sphere_kills_during_fall() {
        let feet = Vec3::new(0.0, 0.0, 0.0);
        assert!(mouth_hits(Vec3::new(0.0, 4.5, 0.0), feet));
        let r = k::MOUTH_KILL_RADIUS + k::PLAYER_RADIUS;
        assert!(mouth_hits(Vec3::new(r - 0.1, 1.0, 0.0), feet));
        assert!(!mouth_hits(Vec3::new(0.0, 1.62 + r, 0.0), feet));
        assert!(!mouth_hits(Vec3::new(r + 0.1, 1.0, 0.0), feet));
    }

    #[test]
    fn near_miss_hurts_only_up_to_8_m() {
        let t = zone::dunes_point(Vec3::ZERO);
        let t = Vec3::new(t.x, terrain::surface_y(t.x, t.z), t.z);
        let mut last_push = f32::MAX;
        for i in 0..=60 {
            let d = k::KILL_RADIUS + 0.2 + i as f32 * 0.15;
            let p = t + Vec3::Z * d;
            let feet = Vec3::new(p.x, terrain::surface_y(p.x, p.z), p.z);
            match impact_hit(t, feet) {
                Hit::Near { push, hurt } => {
                    assert!(d < k::NEAR_RADIUS);
                    if d > k::NEAR_HURT_RADIUS {
                        assert_eq!(hurt, 0.0, "d {d}");
                    } else {
                        assert!(hurt > 0.0 && hurt < 0.5, "d {d}");
                    }
                    assert!(push.xz().length() <= k::NEAR_PUSH + 1e-3 && push.xz().length() <= last_push + 1e-3);
                    assert!(push.z > 0.0, "толкает от T");
                    last_push = push.xz().length();
                }
                Hit::Miss => assert!(d >= k::NEAR_RADIUS - 1e-3, "d {d}"),
                Hit::Kill => panic!("d {d}"),
            }
        }
    }

    #[test]
    fn body_touch_pushes_away() {
        let c = Vec3::new(0.0, 1.0, 0.0);
        let push = body_touch(c, 2.5, Vec3::new(2.0, 0.0, 0.0)).unwrap();
        assert!(push.x > 0.0 && (push.length() - k::BODY_PUSH).abs() < 1e-3);
        assert!(body_touch(c, 2.5, Vec3::new(3.0, 0.0, 0.0)).is_none());
    }

    #[test]
    fn breach_point_prefers_the_asked_side() {
        let p = Vec3::ZERO;
        let facing = Vec2::Y;
        let head = Vec3::new(0.0, -6.0, 18.0);
        let b = pick_breach(p, facing, head, true, 25.0, |_| true).unwrap();
        assert!(b.normalize().dot(facing) < k::BREACH_SIDE_DEG.to_radians().cos());
        assert!((b.length() - 25.0).abs() < 1e-3);
        let f = pick_breach(p, facing, head, false, 25.0, |_| true).unwrap();
        assert!(f.normalize().dot(facing) >= k::BREACH_SIDE_DEG.to_radians().cos());
        // Нет подходящих точек — нет броска.
        assert!(pick_breach(p, facing, head, true, 25.0, |_| false).is_none());
    }
}
