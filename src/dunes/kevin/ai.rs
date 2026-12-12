//! Мозг Кевина под песком (чистая логика, тесты ниже) и руль головы.
//!
//! Состояния: Dormant (спит глубоко, бродит в 140–240 м от игрока) → Tracking (идёт к последней точке
//! вибрации, 14 м/с) → Circling (кружит под игроком на 18 м) → Cooldown (уходит вглубь) → Dormant.
//! Lost — след потерян: бродит у последней точки и засыпает. Конец кружения даёт событие `attack`:
//! `mod.rs` начинает бросок (State::Attack, мозг ждёт), после нырка — Cooldown.
//! Кружение длится 2–4 с; если игрок замер, Кевин ждёт под ним и через 6 с неподвижности сдаётся.
//! Пока не охотится (Dormant, Lost, Cooldown), раз в 4–10 с выныривает дугой на 11 м и зарывается
//! обратно (`arcing`: цель глубины выше песка, руль сам даёт плавную дугу).

use super::tuning as k;
use crate::dunes::zone;
use crate::world::terrain;
use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum State {
    #[default]
    Dormant,
    Tracking,
    Lost,
    Circling,
    /// Бросок (`attack.rs`): головой управляет бросок, мозг ждёт его конца.
    Attack,
    Cooldown,
}

/// Что Кевин «чувствует» про игрока в этом кадре.
#[derive(Clone, Copy, Debug)]
pub struct Senses {
    pub player: Vec3,
    pub player_speed: f32,
    pub vibration: f32,
    /// Сколько секунд вибрация на нуле.
    pub quiet: f32,
    pub on_sand: bool,
    pub in_zone: bool,
    /// Насколько игрок за границей зоны, м.
    pub zone_depth: f32,
    pub alive: bool,
    /// Секунд с последнего возрождения (большое — давно).
    pub since_respawn: f32,
    /// Рядом с игроком постройки.
    pub built_near: bool,
}

impl Senses {
    /// Можно ли вообще охотиться на игрока сейчас.
    pub fn huntable(&self) -> bool {
        self.alive
            && self.in_zone
            && self.on_sand
            && self.since_respawn >= k::RESPAWN_GRACE
            && self.zone_depth >= k::BORDER_SAFE
            && !self.built_near
    }
}

/// События кадра для интерфейса, звука и камеры.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Events {
    pub tracking_started: bool,
    pub lost: bool,
    pub gave_up: bool,
    /// Кружение кончилось, игрок всё ещё на песке: здесь будет атака (этап 4).
    pub attack: bool,
}

/// Куда плыть: точка (по горизонтали), глубина под песком, скорость.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Order {
    pub target: Vec2,
    pub depth: f32,
    pub speed: f32,
}

#[derive(Clone, Debug)]
pub struct Brain {
    pub state: State,
    /// Время в текущем состоянии.
    pub timer: f32,
    /// Сколько длится кружение / остывание.
    pub limit: f32,
    pub last_seen: Vec3,
    pub wander: Vec2,
    /// Игрок неподвижен столько секунд (во время кружения).
    pub still: f32,
    pub circle_angle: f32,
    /// Остывание после броска: пока > 0, выслеживать нельзя.
    pub cooldown: f32,
    /// Сейчас выныривает дугой.
    pub arcing: bool,
    /// Сколько ждать до следующей дуги, с.
    pub arc_wait: f32,
    rng: u32,
}

impl Default for Brain {
    fn default() -> Self {
        Self { state: State::Dormant, timer: 0.0, limit: 0.0, last_seen: Vec3::ZERO, wander: Vec2::ZERO, still: 0.0, circle_angle: 0.0, cooldown: 0.0, arcing: false, arc_wait: 3.0, rng: 0x1234_5679 }
    }
}

/// Притянуть точку внутрь зоны: не ближе `LEASH_MARGIN` к границе и не дальше стены мира.
pub fn leash(p: Vec2) -> Vec2 {
    let half = crate::world::world_half_size() - k::LEASH_WALL;
    let mut p = p.clamp(Vec2::splat(-half), Vec2::splat(half));
    for _ in 0..6 {
        let d = zone::depth(p.x, p.y);
        if d >= k::LEASH_MARGIN {
            break;
        }
        // Наружу — по главной оси (мир квадратный, Дюны вдоль стен).
        let out = if p.x.abs() >= p.y.abs() { Vec2::new(p.x.signum(), 0.0) } else { Vec2::new(0.0, p.y.signum()) };
        p += out * (k::LEASH_MARGIN - d + 4.0);
        p = p.clamp(Vec2::splat(-half), Vec2::splat(half));
    }
    p
}

impl Brain {
    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng >> 8) as f32 / (1u32 << 24) as f32
    }

    /// Случайное 0..1 (для броска).
    pub fn roll(&mut self) -> f32 {
        self.rand()
    }

    pub fn seed(&mut self, s: u32) {
        self.rng = s | 1;
    }

    fn go(&mut self, s: State) {
        self.state = s;
        self.timer = 0.0;
        self.still = 0.0;
    }

    /// Новая точка прогулки вокруг `c` на расстоянии `r`.
    fn pick_wander(&mut self, c: Vec2, r: (f32, f32)) {
        let a = self.rand() * std::f32::consts::TAU;
        let d = r.0 + self.rand() * (r.1 - r.0);
        self.wander = leash(c + Vec2::from_angle(a) * d);
    }

    /// Точка появления, когда игрок вошёл в зону.
    pub fn spawn_point(&mut self, player: Vec3) -> Vec2 {
        self.pick_wander(player.xz(), k::HOME_RADIUS);
        self.wander
    }

    /// Игрок умер: нырнуть и забыть.
    pub fn on_death(&mut self) {
        self.go(State::Dormant);
        self.cooldown = 0.0;
    }

    /// Дуги из песка: ждать, вынырнуть до высоты `ARC_HEIGHT`, снова зарыться.
    pub fn arc_tick(&mut self, head: Vec3, dt: f32, every: (f32, f32)) {
        if self.arcing {
            if head.y > terrain::surface_y(head.x, head.z) + k::ARC_HEIGHT * 0.8 {
                self.arcing = false;
                self.arc_wait = every.0 + self.rand() * (every.1 - every.0);
            }
        } else {
            self.arc_wait -= dt;
            if self.arc_wait <= 0.0 {
                self.arcing = true;
            }
        }
    }

    /// Отладочное демо: плавать вокруг `center` и часто выныривать.
    pub fn demo_order(&mut self, center: Vec2, head: Vec3, dt: f32) -> Order {
        if head.xz().distance(self.wander) < k::WANDER_REACHED || self.wander.distance(center) > k::DEMO_RADIUS.1 * 1.5 {
            let a = self.rand() * std::f32::consts::TAU;
            let d = k::DEMO_RADIUS.0 + self.rand() * (k::DEMO_RADIUS.1 - k::DEMO_RADIUS.0);
            self.wander = center + Vec2::from_angle(a) * d;
        }
        self.arc_tick(head, dt, k::DEMO_ARC_EVERY);
        let depth = if self.arcing { -k::ARC_HEIGHT } else { k::DEPTH_MIN };
        Order { target: self.wander, depth, speed: k::ARC_SPEED }
    }

    /// Шаг мозга. `head` — голова Кевина.
    pub fn step(&mut self, s: &Senses, head: Vec3, dt: f32) -> Events {
        let mut ev = Events::default();
        self.timer += dt;
        self.cooldown = (self.cooldown - dt).max(0.0);
        if self.state == State::Attack {
            self.arcing = false;
            return ev;
        }
        let hunt = s.huntable();
        let flat = |a: Vec3, b: Vec3| a.xz().distance(b.xz());
        // Мёртв или вне зоны — интерес пропадает сразу.
        if (!s.alive || !s.in_zone) && self.state != State::Dormant && self.state != State::Cooldown {
            ev.gave_up = true;
            self.go(State::Dormant);
        }
        match self.state {
            State::Dormant => {
                if hunt && self.cooldown <= 0.0 && s.vibration >= k::VIB_TRACK_AT {
                    self.last_seen = s.player;
                    ev.tracking_started = true;
                    self.go(State::Tracking);
                } else if head.xz().distance(self.wander) < k::WANDER_REACHED || self.wander.distance(s.player.xz()) > k::HOME_RADIUS.1 * 1.4 {
                    self.pick_wander(s.player.xz(), k::HOME_RADIUS);
                }
            }
            State::Tracking => {
                if !hunt || s.quiet >= k::LOST_AFTER_QUIET {
                    ev.lost = true;
                    self.go(State::Lost);
                    self.pick_wander(self.last_seen.xz(), (0.0, k::LOST_WANDER_RADIUS));
                } else {
                    if s.vibration > 0.0 {
                        self.last_seen = s.player;
                    }
                    if flat(head, self.last_seen) < k::CIRCLE_START_DIST {
                        self.go(State::Circling);
                        self.limit = k::CIRCLE_SECS.0 + self.rand() * (k::CIRCLE_SECS.1 - k::CIRCLE_SECS.0);
                        let off = head.xz() - s.player.xz();
                        self.circle_angle = off.y.atan2(off.x);
                    }
                }
            }
            State::Lost => {
                if hunt && s.vibration >= k::VIB_TRACK_AT {
                    self.last_seen = s.player;
                    self.go(State::Tracking);
                } else if self.timer >= k::LOST_WANDER_SECS {
                    ev.gave_up = true;
                    self.go(State::Dormant);
                } else if head.xz().distance(self.wander) < k::WANDER_REACHED * 0.5 {
                    self.pick_wander(self.last_seen.xz(), (0.0, k::LOST_WANDER_RADIUS));
                }
            }
            State::Circling => {
                self.still = if s.player_speed < k::STILL_SPEED { self.still + dt } else { 0.0 };
                self.circle_angle += k::SPEED_CIRCLING / k::CIRCLE_RADIUS * dt;
                if !hunt {
                    ev.lost = true;
                    self.go(State::Lost);
                    self.pick_wander(self.last_seen.xz(), (0.0, k::LOST_WANDER_RADIUS));
                } else if self.still >= k::CIRCLE_GIVE_UP_STILL {
                    ev.gave_up = true;
                    self.go(State::Dormant);
                } else if self.timer >= self.limit && self.still < 0.5 {
                    // Игрок двигается по песку — бросок. Начать его должен вызывающий
                    // (`begin_attack`), иначе (некуда вынырнуть) — остывание.
                    ev.attack = true;
                    self.start_cooldown(s.player);
                }
            }
            // Сюда не попадает: в броске шаг выходит раньше.
            State::Attack => {}
            State::Cooldown => {
                if self.timer >= self.limit {
                    self.go(State::Dormant);
                }
            }
        }
        // Дуги — только пока не охотится (выслеживает и кружит скрытно).
        if matches!(self.state, State::Dormant | State::Lost | State::Cooldown) {
            self.arc_tick(head, dt, k::ARC_EVERY);
        } else {
            self.arcing = false;
        }
        ev
    }

    /// Бросок начался: ждать его конца (`start_cooldown` после нырка).
    pub fn begin_attack(&mut self) {
        self.go(State::Attack);
        self.arcing = false;
    }

    /// Остывание: уйти вглубь и в сторону, не выслеживать 6–10 с.
    pub fn start_cooldown(&mut self, player: Vec3) {
        self.go(State::Cooldown);
        self.limit = k::COOLDOWN_SECS.0 + self.rand() * (k::COOLDOWN_SECS.1 - k::COOLDOWN_SECS.0);
        self.cooldown = self.limit;
        self.pick_wander(player.xz(), (60.0, 110.0));
    }

    /// Куда плыть сейчас.
    pub fn order(&self, s: &Senses) -> Order {
        let (target, depth, speed) = match self.state {
            State::Dormant => (self.wander, k::DEPTH_DORMANT, k::SPEED_DORMANT),
            State::Tracking => (self.last_seen.xz(), k::DEPTH_MIN, k::SPEED_TRACKING),
            State::Lost => (self.wander, k::DEPTH_MAX, k::SPEED_DORMANT * 1.5),
            State::Circling => {
                // Цель чуть впереди по кругу, иначе голова не успевает за ней.
                let a = self.circle_angle + 0.6;
                (s.player.xz() + Vec2::from_angle(a) * k::CIRCLE_RADIUS, k::DEPTH_MIN, k::SPEED_CIRCLING)
            }
            State::Cooldown | State::Attack => (self.wander, k::DEPTH_DORMANT, k::SPEED_TRACKING * 0.8),
        };
        let (depth, speed) = if self.arcing { (-k::ARC_HEIGHT, k::ARC_SPEED) } else { (depth, speed) };
        Order { target: leash(target), depth, speed }
    }
}

/// Голова: где, курс и наклон (радианы), их скорости, скорость хода.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Head {
    pub pos: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub yaw_rate: f32,
    pub pitch_rate: f32,
    pub speed: f32,
}

fn wrap(a: f32) -> f32 {
    (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

impl Head {
    /// Направление хода (yaw 0 — к +Z).
    pub fn dir(&self) -> Vec3 {
        Vec3::new(self.yaw.sin() * self.pitch.cos(), self.pitch.sin(), self.yaw.cos() * self.pitch.cos())
    }

    pub fn face(&mut self, d: Vec3) {
        let d = d.normalize_or(Vec3::Z);
        self.yaw = d.x.atan2(d.z);
        self.pitch = d.y.clamp(-1.0, 1.0).asin();
    }

    /// Плавный руль к цели под песком: поворот не быстрее `TURN_RATE_DEG`, скорость поворота
    /// меняется плавно (без рывков), глубина идёт за рельефом впереди.
    pub fn steer(&mut self, o: Order, dt: f32) {
        let max = k::TURN_RATE_DEG.to_radians();
        let to = o.target - self.pos.xz();
        let want_yaw = if to.length_squared() > 0.01 { to.x.atan2(to.y) } else { self.yaw };
        let ahead = self.pos.xz() + Vec2::new(self.yaw.sin(), self.yaw.cos()) * 10.0;
        let want_y = terrain::surface_y(ahead.x, ahead.y) - o.depth;
        let want_pitch = ((want_y - self.pos.y) / 10.0).atan().clamp(-k::MAX_PITCH_DEG.to_radians(), k::MAX_PITCH_DEG.to_radians());
        // Желаемая скорость поворота пропорциональна ошибке, сама скорость поворота — с разгоном.
        let turn_accel = max * 3.0;
        let yr = (wrap(want_yaw - self.yaw) * 1.6).clamp(-max, max);
        self.yaw_rate += (yr - self.yaw_rate).clamp(-turn_accel * dt, turn_accel * dt);
        let pr = ((want_pitch - self.pitch) * 1.6).clamp(-max, max);
        self.pitch_rate += (pr - self.pitch_rate).clamp(-turn_accel * dt, turn_accel * dt);
        self.yaw = wrap(self.yaw + self.yaw_rate * dt);
        self.pitch = (self.pitch + self.pitch_rate * dt).clamp(-k::MAX_PITCH_DEG.to_radians(), k::MAX_PITCH_DEG.to_radians());
        self.speed += (o.speed - self.speed).clamp(-k::ACCEL * dt, k::ACCEL * dt);
        self.pos += self.dir() * self.speed * dt;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deep_point() -> Vec3 {
        zone::dunes_point(Vec3::ZERO)
    }

    fn senses(p: Vec3) -> Senses {
        Senses {
            player: p,
            player_speed: 3.0,
            vibration: 1.2,
            quiet: 0.0,
            on_sand: true,
            in_zone: true,
            zone_depth: zone::depth(p.x, p.z),
            alive: true,
            since_respawn: 100.0,
            built_near: false,
        }
    }

    fn run(b: &mut Brain, s: &Senses, head: &mut Head, secs: f32) -> Events {
        let dt = 1.0 / 30.0;
        let mut all = Events::default();
        for _ in 0..(secs / dt) as usize {
            let e = b.step(s, head.pos, dt);
            all.tracking_started |= e.tracking_started;
            all.lost |= e.lost;
            all.gave_up |= e.gave_up;
            all.attack |= e.attack;
            head.steer(b.order(s), dt);
        }
        all
    }

    #[test]
    fn tracks_at_threshold_only() {
        let p = deep_point();
        let mut b = Brain::default();
        let mut s = senses(p);
        s.vibration = k::VIB_TRACK_AT - 0.01;
        b.step(&s, p + Vec3::X * 150.0, 0.1);
        assert_eq!(b.state, State::Dormant);
        s.vibration = k::VIB_TRACK_AT;
        assert!(b.step(&s, p + Vec3::X * 150.0, 0.1).tracking_started);
        assert_eq!(b.state, State::Tracking);
    }

    #[test]
    fn loses_track_after_4_quiet_seconds() {
        let p = deep_point();
        let mut b = Brain { state: State::Tracking, last_seen: p, ..default() };
        let mut s = senses(p);
        s.vibration = 0.0;
        s.quiet = k::LOST_AFTER_QUIET - 0.1;
        b.step(&s, p + Vec3::X * 100.0, 0.05);
        assert_eq!(b.state, State::Tracking);
        s.quiet = k::LOST_AFTER_QUIET;
        assert!(b.step(&s, p + Vec3::X * 100.0, 0.05).lost);
        assert_eq!(b.state, State::Lost);
        // Бродит у последней точки и засыпает.
        let mut head = Head { pos: p + Vec3::new(100.0, -8.0, 0.0), ..default() };
        let e = run(&mut b, &s, &mut head, k::LOST_WANDER_SECS + 0.5);
        assert!(e.gave_up && b.state == State::Dormant);
    }

    #[test]
    fn gives_up_after_6_still_seconds_while_circling() {
        let p = deep_point();
        let mut b = Brain { state: State::Circling, limit: 3.0, last_seen: p, ..default() };
        let mut s = senses(p);
        s.player_speed = 0.0;
        // Стоит — вибрация спадает ниже порога, заново выследить сразу не выйдет.
        s.vibration = 0.5;
        let mut head = Head { pos: p + Vec3::new(18.0, -6.0, 0.0), speed: 10.0, ..default() };
        let e = run(&mut b, &s, &mut head, k::CIRCLE_GIVE_UP_STILL - 0.2);
        assert!(!e.attack && !e.gave_up, "замер — не бросается");
        let e = run(&mut b, &s, &mut head, 0.4);
        assert!(e.gave_up && b.state == State::Dormant);
    }

    #[test]
    fn circling_ends_in_attack_then_cooldown() {
        let p = deep_point();
        let mut b = Brain::default();
        let s = senses(p);
        let mut head = Head { pos: p + Vec3::new(120.0, -10.0, 0.0), yaw: -1.57, ..default() };
        let e = run(&mut b, &s, &mut head, 30.0);
        assert!(e.tracking_started && e.attack, "{:?}", b.state);
        // Во время остывания не выслеживает даже при сильной вибрации.
        let mut b = Brain::default();
        b.start_cooldown(p);
        let lim = b.limit;
        assert!((k::COOLDOWN_SECS.0..=k::COOLDOWN_SECS.1).contains(&lim));
        let e = run(&mut b, &s, &mut head, lim - 0.2);
        assert!(!e.tracking_started);
        let e = run(&mut b, &s, &mut head, 0.5);
        assert!(e.tracking_started);
    }

    #[test]
    fn never_hunts_when_not_allowed() {
        let p = deep_point();
        let cases: [fn(&mut Senses); 6] = [
            |s| s.since_respawn = k::RESPAWN_GRACE - 1.0,
            |s| s.on_sand = false,
            |s| s.built_near = true,
            |s| s.zone_depth = k::BORDER_SAFE - 1.0,
            |s| s.in_zone = false,
            |s| s.alive = false,
        ];
        for (i, f) in cases.iter().enumerate() {
            let mut s = senses(p);
            f(&mut s);
            let mut b = Brain::default();
            let mut head = Head { pos: p + Vec3::new(60.0, -10.0, 0.0), ..default() };
            let e = run(&mut b, &s, &mut head, 20.0);
            assert!(!e.tracking_started && !e.attack, "случай {i}");
            // Уже выслеживал — бросает.
            let mut b = Brain { state: State::Circling, limit: 0.1, last_seen: p, ..default() };
            let e = run(&mut b, &s, &mut head, 1.0);
            assert!(!e.attack && b.state != State::Circling, "случай {i}");
        }
    }

    #[test]
    fn death_resets() {
        let mut b = Brain { state: State::Circling, ..default() };
        b.on_death();
        assert_eq!(b.state, State::Dormant);
    }

    #[test]
    fn head_never_leaves_the_zone() {
        // 10 000 шагов: игрок бродит по Дюнам и у самой границы, Кевин гоняется за ним.
        let start = deep_point();
        let mut b = Brain::default();
        b.seed(7);
        let mut head = Head { pos: Vec3::new(start.x, start.y - 10.0, start.z), ..default() };
        let mut player = start;
        let mut a: f32 = 0.0;
        let dt = 1.0 / 20.0;
        let mut min_depth = f32::MAX;
        for i in 0..10_000 {
            a += (i as f32 * 0.013).sin() * 0.08;
            player += Vec3::new(a.cos(), 0.0, a.sin()) * 5.0 * dt;
            // Игрок не уходит из зоны и не упирается в стену.
            let half = crate::world::world_half_size() - 5.0;
            player.x = player.x.clamp(-half, half);
            player.z = player.z.clamp(-half, half);
            if zone::depth(player.x, player.z) < 2.0 {
                a += std::f32::consts::PI;
            }
            let mut s = senses(player);
            s.vibration = if (i / 400) % 3 == 0 { 0.0 } else { 1.3 };
            s.quiet = if s.vibration == 0.0 { 10.0 } else { 0.0 };
            b.step(&s, head.pos, dt);
            head.steer(b.order(&s), dt);
            min_depth = min_depth.min(zone::depth(head.pos.x, head.pos.z));
            let lim = crate::world::world_half_size();
            assert!(head.pos.x.abs() < lim && head.pos.z.abs() < lim, "шаг {i}: за стеной");
        }
        assert!(min_depth > 0.0, "голова вышла из зоны: {min_depth}");
    }

    #[test]
    fn idle_kevin_arcs_out_of_the_sand_and_dives_back() {
        let p = deep_point();
        let mut b = Brain::default();
        let mut s = senses(p);
        s.vibration = 0.0;
        s.quiet = 10.0;
        let mut head = Head { pos: p + Vec3::new(90.0, -10.0, 0.0), ..default() };
        let dt = 1.0 / 30.0;
        let (mut arcs, mut above) = (0, false);
        for _ in 0..(60.0 / dt) as usize {
            b.step(&s, head.pos, dt);
            head.steer(b.order(&s), dt);
            let h = head.pos.y - terrain::surface_y(head.pos.x, head.pos.z);
            if h > 4.0 && !above {
                above = true;
            } else if h < -4.0 && above {
                above = false;
                arcs += 1;
            }
        }
        assert!(arcs >= 3, "дуг за минуту: {arcs}");
    }

    #[test]
    fn steering_is_smooth_and_follows_terrain() {
        let p = deep_point();
        let mut head = Head { pos: Vec3::new(p.x, p.y - 8.0, p.z), speed: k::SPEED_TRACKING, ..default() };
        let o = Order { target: p.xz() + Vec2::new(-200.0, 50.0), depth: 8.0, speed: k::SPEED_TRACKING };
        let dt = 1.0 / 144.0;
        let mut last = head;
        for _ in 0..(10.0 / dt) as usize {
            head.steer(o, dt);
            let turn = (head.yaw - last.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            assert!(turn.abs() <= k::TURN_RATE_DEG.to_radians() * dt + 1e-5);
            assert!(head.pos.distance(last.pos) < 0.2);
            last = head;
        }
        let below = terrain::surface_y(head.pos.x, head.pos.z) - head.pos.y;
        assert!((3.0..14.0).contains(&below), "глубина {below}");
    }
}
