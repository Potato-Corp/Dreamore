//! Поза тела игрока из нескольких чисел (docs/PLAYER_BODY_ANIM_EN.md). Чистая логика без Bevy-систем:
//! её берёт фигура любого игрока (`avatar`), поэтому все видят одинаковую позу.
//!
//! Устройство:
//! - Вход — то, что приходит по сети (`wire::Pose`: положение, yaw, pitch, присед, режим), плюс время.
//! - `Motion` — сглаженное состояние фигуры за кадры: скорость и направление по смещению, фаза шага,
//!   поворот корпуса (догоняет взгляд и направление ходьбы, шея не крутится больше `NECK_MAX`),
//!   плавные присед, взгляд, прыжок и плавание. `Motion::step` даёт `Drive` на этот кадр.
//! - `solve(&Drive) -> Body` — углы суставов. Взгляд делится между поясницей, грудью, шеей и головой
//!   (голова в сумме смотрит ровно туда, куда игрок). Ноги ставятся на землю двухзвенной IK
//!   (`leg_ik`): при приседе таз опускается, колени сгибаются сами.
//!
//! Знаки: угол X сустава > 0 — конечность уходит вперёд (вниз направленная кость поворачивается к −Z,
//! куда смотрит фигура), корпус при X > 0 отклоняется назад. Y > 0 — поворот влево.

use std::f32::consts::{PI, TAU};

// Скелет (м). Ступни в начале координат фигуры, глаза около 1,62 м.
/// Высота бедра у стоящего, чуть ниже вытянутой ноги — колени мягкие.
pub const HIP_Y: f32 = 0.67;
/// Бедро и голень: от сустава до сустава и от колена до низа стопы.
pub const THIGH: f32 = 0.35;
pub const SHIN: f32 = 0.34;
/// Бедро от середины таза в сторону.
pub const HIP_X: f32 = 0.135;
/// От таза: до поясницы, до плеч, до шеи.
pub const WAIST_UP: f32 = 0.22;
/// Второй сгиб спины (грудь) над поясницей.
pub const CHEST_AT: f32 = 0.18;
pub const SHOULDER_UP: f32 = 0.70;
pub const SHOULDER_X: f32 = 0.31;
pub const NECK_UP: f32 = 0.77;
/// Центр головы над шеей.
pub const HEAD_UP: f32 = 0.16;
pub const UPPER_ARM: f32 = 0.22;
/// Насколько таз опускается при полном приседе.
pub const CROUCH_DROP: f32 = 0.3;
/// Шея поворачивается не больше, дальше корпус доворачивает.
pub const NECK_MAX: f32 = 0.9;
/// Дальше этого голова не отворачивается даже на миг (резкий разворот): корпус тянется сразу.
pub const NECK_HARD: f32 = 1.5;
/// Ближе стопа к бедру не подтягивается: колено не складывается больше ~145°.
const LEG_MIN: f32 = 0.22;
/// Скорость (м/с), с которой шаг становится бегом.
const RUN_FROM: f32 = 5.5;
const RUN_FULL: f32 = 8.0;

/// Параметры позы на кадр.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drive {
    /// Куда смотрит, вверх > 0, радианы.
    pub pitch: f32,
    /// Голова относительно корпуса по горизонтали.
    pub twist: f32,
    pub crouch: f32,
    /// Скорость по земле, м/с.
    pub speed: f32,
    /// Ход относительно корпуса: 1 — вперёд, −1 — спиной, 0 — боком.
    pub ahead: f32,
    /// Фаза шага (левая нога), радианы.
    pub phase: f32,
    /// В воздухе / плывёт, 0..1 (плавно).
    pub air: f32,
    pub swim: f32,
    /// Время, с, — для дыхания.
    pub t: f32,
    /// Инерция (`Motion`): наклон корпуса от разгона (> 0 — вперёд), руки вперёд при торможении,
    /// присед от приземления 0..1, вертикальная скорость в воздухе (−1 падает .. 1 взлетает).
    pub lean: f32,
    pub carry: f32,
    pub land: f32,
    pub rise: f32,
    /// Полёт в креативе 0..1 (плавно) и наклон корпуса по ходу полёта, рад (> 0 — вперёд).
    pub fly: f32,
    pub tilt: f32,
    /// Вздрагивание от удара 0..~0,5: корпус и голова назад, руки в стороны.
    pub flinch: f32,
}

/// Нога: X и Z тазобедренного (относительно таза), X колена (относительно бедра).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Leg {
    pub hip: f32,
    pub hip_z: f32,
    pub knee: f32,
}

/// Рука: X и Z плеча (относительно груди), X локтя.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Arm {
    pub shoulder: f32,
    pub out: f32,
    pub elbow: f32,
}

/// Углы суставов. `legs` и `arms`: [левая, правая].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Body {
    /// Высота таза над ступнями.
    pub pelvis_y: f32,
    pub pelvis: f32,
    pub pelvis_roll: f32,
    pub waist: f32,
    pub chest: f32,
    pub chest_yaw: f32,
    pub neck: f32,
    pub neck_yaw: f32,
    pub head: f32,
    pub head_yaw: f32,
    pub legs: [Leg; 2],
    pub arms: [Arm; 2],
}

/// Сторона: левая −1, правая +1 (по оси X фигуры).
pub const SIDES: [f32; 2] = [-1.0, 1.0];

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let k = ((x - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// Разница углов по короткой дуге, −π..π.
pub fn wrap(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

/// Двухзвенная нога: стопа в точке (`fwd` вперёд, `up` вверх) от бедра → (угол бедра, угол колена).
/// Колено всегда сгибается вперёд. До недостижимой точки нога тянется, слишком близкую не поджимает.
pub fn leg_ik(fwd: f32, up: f32) -> (f32, f32) {
    let d = (fwd * fwd + up * up).sqrt().clamp(LEG_MIN, THIGH + SHIN - 1e-4);
    let aim = fwd.atan2(-up);
    let cos = |x: f32| x.clamp(-1.0, 1.0).acos();
    let at_hip = cos((THIGH * THIGH + d * d - SHIN * SHIN) / (2.0 * THIGH * d));
    let at_knee = cos((THIGH * THIGH + SHIN * SHIN - d * d) / (2.0 * THIGH * SHIN));
    (aim + at_hip, -(PI - at_knee))
}

/// Где стопа при этих углах (обратная проверка IK).
#[cfg(test)]
pub fn foot_at(hip: f32, knee: f32) -> (f32, f32) {
    let (b, c) = (hip, hip + knee);
    (THIGH * b.sin() + SHIN * c.sin(), -THIGH * b.cos() - SHIN * c.cos())
}

/// Поза по параметрам. Одна функция для всех фигур — так все видят одно и то же.
pub fn solve(d: &Drive) -> Body {
    let crouch = d.crouch.clamp(0.0, 1.0);
    let air = d.air.clamp(0.0, 1.0);
    let swim = d.swim.clamp(0.0, 1.0);
    let pitch = d.pitch.clamp(-1.45, 1.45);
    let twist = d.twist.clamp(-NECK_HARD, NECK_HARD);
    // Насколько идёт (0..1) и бежит (0..1).
    let walk = (d.speed / 3.0).clamp(0.0, 1.0) * (1.0 - air) * (1.0 - swim);
    let run = smoothstep(RUN_FROM, RUN_FULL, d.speed) * walk;
    let (s, c2) = (d.phase.sin(), (2.0 * d.phase).cos());
    let breath = (d.t * 1.7).sin() * 0.02 * (1.0 - walk);
    let lean = d.lean.clamp(-0.3, 0.3);
    let carry = d.carry.clamp(-0.3, 0.5);
    let land = d.land.clamp(0.0, 1.0);
    let rise = d.rise.clamp(-1.0, 1.0);
    let fall = (-rise).max(0.0) * air;
    let fly = d.fly.clamp(0.0, 1.0);
    let tilt = d.tilt.clamp(-0.4, 0.9);
    let flinch = d.flinch.clamp(-0.2, 0.6);

    let mut b = Body::default();
    // Таз: присед опускает и наклоняет вперёд; шаг слегка подбрасывает и качает с боку на бок.
    let bob = (0.025 + 0.04 * run) * walk * (0.5 + 0.5 * c2);
    // Приземление: таз проседает и подаётся вперёд, колени гасят удар (IK ставит стопы сама).
    b.pelvis_y = HIP_Y - CROUCH_DROP * crouch - bob - 0.08 * air - 0.2 * land;
    // Полёт: всё тело наклоняется по ходу (таз несёт корпус, голова сама держит взгляд).
    b.pelvis = -0.42 * crouch - 0.12 * run - 1.15 * swim - 0.22 * land - tilt * fly;
    b.pelvis_roll = 0.05 * walk * s * (1.0 - 0.5 * run);

    // Корпус: взгляд делится по позвоночнику, при беге корпус подаётся вперёд,
    // в приседе грудь чуть выпрямляется (спина не складывается пополам).
    let look = pitch * (1.0 - 0.5 * swim);
    // Разгон наклоняет корпус вперёд, торможение — назад (голова всё равно смотрит куда надо).
    b.waist = 0.12 * look - 0.12 * crouch - 0.1 * run - 0.55 * lean + 0.45 * flinch;
    b.chest = 0.2 * look + 0.1 * crouch + breath - 0.06 * run - 0.35 * lean + 0.3 * flinch;
    b.neck = 0.26 * look + 0.18 * crouch;
    // Голова добирает взгляд до точного: всё, что не взял корпус. Плывущий держит голову над водой.
    let bent = b.pelvis + b.waist + b.chest + b.neck;
    // Вздрогнул — голова на миг откидывается сверх взгляда.
    b.head = ((pitch - bent) * (1.0 - swim) + (0.25 - bent) * swim + 0.35 * flinch).clamp(-1.1, 1.3);
    // Поворот головы: часть берёт грудь, остальное шея и голова. При ходьбе грудь качается навстречу ногам.
    b.chest_yaw = 0.25 * twist + 0.14 * walk * s;
    b.neck_yaw = 0.3 * twist - 0.07 * walk * s;
    b.head_yaw = twist - b.chest_yaw - b.neck_yaw;

    // Ноги: стопы на земле (IK), шаг вперёд-назад с подъёмом на переносе.
    let stride = (0.16 + 0.12 * run) * walk * d.ahead.clamp(-1.0, 1.0).signum() * d.ahead.abs().clamp(0.35, 1.0);
    let lift = (0.09 + 0.12 * run) * walk;
    for (i, leg) in b.legs.iter_mut().enumerate() {
        let ph = d.phase + i as f32 * PI;
        let swing = ph.cos().max(0.0);
        let mut fwd = stride * ph.sin() + 0.07 * crouch;
        let mut up = lift * swing.powf(1.5);
        // В воздухе ноги поджаты, одна чуть впереди; на взлёте сильнее, при падении тянутся к земле.
        fwd = mix(fwd, 0.1 + 0.08 * SIDES[i], air);
        up = mix(up, 0.24 + 0.07 * rise, air);
        // Бедро опущено (присед) — ставим стопу от его высоты. Таз качается — бедро выше или ниже.
        let hip_h = b.pelvis_y + SIDES[i] * HIP_X * b.pelvis_roll.sin();
        let (hip, knee) = leg_ik(fwd, up - hip_h);
        // Углы IK отсчитаны от вертикали, а бедро висит на наклонённом тазе.
        let mut hip = hip - b.pelvis;
        let mut knee = knee;
        // Плывёт — ноги болтаются ножницами, без земли.
        let kick = (2.0 * d.phase + i as f32 * PI).sin();
        hip = mix(hip, 0.15 + 0.3 * kick, swim);
        knee = mix(knee, -0.35 - 0.25 * kick.max(0.0), swim);
        // Летит — ноги вытянуты вдоль наклонённого тела, чуть врозь по высоте, колени мягкие.
        hip = mix(hip, -0.05 + 0.08 * SIDES[i] - 0.1 * tilt, fly);
        knee = mix(knee, -0.2 - 0.15 * tilt.max(0.0), fly);
        *leg = Leg { hip, hip_z: -b.pelvis_roll + SIDES[i] * (0.04 + 0.05 * crouch + 0.12 * air), knee };
    }

    // Руки: навстречу ногам, при беге локти согнуты, в приседе руки чуть впереди, в прыжке в стороны.
    for (i, arm) in b.arms.iter_mut().enumerate() {
        let leg_ph = d.phase + (1 - i) as f32 * PI;
        let swing = (0.35 + 0.45 * run) * walk * leg_ph.sin() * d.ahead.signum();
        // Остановился — кисти по инерции уходят чуть вперёд; падает — руки поднимаются для равновесия.
        let shoulder = swing + 0.35 * crouch - 0.1 * look - 0.15 * air + carry + 0.3 * land + 0.4 * fall;
        let elbow = -(0.2 + 1.1 * run + 0.5 * crouch) * (1.0 - air * 0.5) + breath * 2.0 - 0.35 * land;
        let out = SIDES[i] * (0.08 + 0.55 * air + 0.04 * walk + 0.12 * land + 0.15 * fall);
        // Гребок: руки уходят вперёд над головой и разводятся в стороны.
        let stroke = d.phase;
        let mut a = Arm {
            shoulder: mix(shoulder, 2.5 + 0.45 * stroke.sin(), swim),
            out: mix(out, SIDES[i] * (0.35 + 0.35 * stroke.cos()), swim),
            elbow: mix(elbow, -0.25 - 0.3 * stroke.cos().max(0.0), swim),
        };
        // Полёт: руки чуть назад вдоль тела (быстрее — дальше), висит на месте — слегка в стороны.
        let fast = (tilt / 0.6).clamp(0.0, 1.0);
        a.shoulder = mix(a.shoulder, 0.05 - 0.4 * fast, fly);
        a.out = mix(a.out, SIDES[i] * (0.25 - 0.1 * fast), fly);
        a.elbow = mix(a.elbow, -0.3 + 0.15 * fast, fly);
        // Вздрогнул — руки вскидываются в стороны.
        a.shoulder += 0.35 * flinch;
        a.out += SIDES[i] * 0.45 * flinch;
        *arm = a;
    }
    b
}

/// Что известно о фигуре в этом кадре (обычно — из `wire::Pose` на момент показа).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen {
    pub pos: [f32; 3],
    /// Куда смотрит (yaw игрока).
    pub yaw: f32,
    pub pitch: f32,
    pub crouch: f32,
    pub air: bool,
    pub swim: bool,
    /// Скорость по снимкам сети (м/с); `None` — считать по смещению между кадрами.
    pub vel: Option<[f32; 3]>,
    /// Летит в креативе.
    pub fly: bool,
    /// Счётчик ударов по игроку (`wire::Pose::hurt`).
    pub hurt: u8,
}

/// Пружина с затуханием: значение тянется к цели, проскакивает её чуть-чуть и успокаивается.
#[derive(Clone, Copy, Debug, Default)]
struct Spring {
    x: f32,
    v: f32,
}

impl Spring {
    /// Шаг на `dt` к `target`: жёсткость `k` (1/с²), затухание `c` (1/с). Мелкими шагами — устойчиво.
    fn step(&mut self, target: f32, k: f32, c: f32, dt: f32) -> f32 {
        let n = (dt / 0.01).ceil().max(1.0);
        let h = dt / n;
        for _ in 0..n as usize {
            self.v += (k * (target - self.x) - c * self.v) * h;
            self.x += self.v * h;
        }
        self.x
    }
}

/// Сглаженное состояние фигуры между кадрами.
#[derive(Clone, Copy, Debug, Default)]
pub struct Motion {
    last: Option<[f32; 3]>,
    /// Сглаженная скорость по земле (x, z), м/с.
    vel: [f32; 2],
    /// Скорость шага: растёт быстро, падает медленно — ноги и руки дотягивают шаг, а не замирают.
    gait: f32,
    /// Скорость вперёд по корпусу в прошлом кадре и сглаженное ускорение по ней.
    fwd: f32,
    accel: f32,
    lean: Spring,
    carry: Spring,
    land: Spring,
    /// Вертикальная скорость (сглаженная) и с какой скоростью падал перед приземлением.
    vy: f32,
    fall: f32,
    was_air: bool,
    /// Ход относительно корпуса в последнем движении: остановился — шаг дотягивается в ту же сторону.
    ahead: f32,
    phase: f32,
    /// Куда повёрнут корпус (yaw).
    pub body_yaw: f32,
    pitch: f32,
    crouch: f32,
    air: f32,
    swim: f32,
    t: f32,
    fly: f32,
    tilt: f32,
    flinch: Spring,
    /// Последний увиденный счётчик ударов (`None` — ещё не видели).
    hurt: Option<u8>,
}

/// Доля пути к цели за `dt` при скорости `rate` (1/с): одинаково при любом FPS.
fn ease(rate: f32, dt: f32) -> f32 {
    1.0 - (-rate * dt).exp()
}

/// Направление (yaw), куда смотрит игрок при движении по (x, z): yaw 0 — к −Z.
pub fn yaw_of(x: f32, z: f32) -> f32 {
    (-x).atan2(-z)
}

/// Куда тянется корпус: при ходьбе — по ходу (спиной вперёд — наоборот), стоя — остаётся,
/// пока голова не отвернулась дальше `NECK_MAX`. Корпус никогда не дальше `NECK_MAX` от взгляда.
pub fn body_target(body: f32, look: f32, moving: Option<f32>) -> f32 {
    let mut target = match moving {
        Some(dir) if wrap(dir - look).abs() > 1.75 => dir + PI,
        Some(dir) => dir,
        None => body,
    };
    let off = wrap(target - look);
    let lim = if moving.is_some() { 1.1 } else { NECK_MAX };
    if off.abs() > lim {
        target = look + off.signum() * lim;
    }
    target
}

impl Motion {
    /// Новое состояние сразу в позе `s` (без доворота и шагов с нуля).
    pub fn new(s: &Seen) -> Motion {
        Motion {
            last: Some(s.pos),
            body_yaw: s.yaw,
            pitch: s.pitch,
            crouch: s.crouch,
            was_air: s.air,
            air: f32::from(u8::from(s.air)),
            fly: f32::from(u8::from(s.fly)),
            hurt: Some(s.hurt),
            ahead: 1.0,
            ..Default::default()
        }
    }

    /// Шаг на `dt` секунд к позе `s` → параметры позы.
    pub fn step(&mut self, s: &Seen, dt: f32) -> Drive {
        let dt = dt.clamp(1e-4, 0.1);
        self.t += dt;
        let (mut vx, mut vz, mut vy) = (0.0, 0.0, 0.0);
        if let Some(v) = s.vel {
            (vx, vy, vz) = (v[0], v[1], v[2]);
        } else if let Some(l) = self.last {
            let (dx, dy, dz) = (s.pos[0] - l[0], s.pos[1] - l[1], s.pos[2] - l[2]);
            // Скачок (телепорт, рывок сети) — не шаг.
            if dx * dx + dz * dz < 9.0 && dy.abs() < 3.0 {
                (vx, vy, vz) = (dx / dt, dy / dt, dz / dt);
            }
        }
        self.last = Some(s.pos);
        let k = ease(10.0, dt);
        self.vel[0] += (vx - self.vel[0]) * k;
        self.vel[1] += (vz - self.vel[1]) * k;
        let speed = (self.vel[0].powi(2) + self.vel[1].powi(2)).sqrt();
        self.gait += (speed - self.gait) * ease(if speed > self.gait { 9.0 } else { 3.2 }, dt);
        self.vy += (vy.clamp(-30.0, 30.0) - self.vy) * ease(12.0, dt);
        self.pitch += (s.pitch - self.pitch) * ease(14.0, dt);
        self.crouch += (s.crouch - self.crouch) * ease(14.0, dt);
        self.air += (f32::from(u8::from(s.air)) - self.air) * ease(9.0, dt);
        self.swim += (f32::from(u8::from(s.swim)) - self.swim) * ease(5.0, dt);

        let moving = (speed > 0.6).then(|| yaw_of(self.vel[0], self.vel[1]));
        let target = body_target(self.body_yaw, s.yaw, moving);
        // Корпус догоняет плавно; стоя — медленнее, при ходьбе быстрее.
        // Голова отвернулась за предел (резкий разворот) — корпус догоняет быстрее.
        let behind = wrap(s.yaw - self.body_yaw).abs() > NECK_MAX + 0.05;
        let rate = if behind { 11.0 } else if moving.is_some() { 7.0 } else { 4.0 };
        self.body_yaw = wrap(self.body_yaw + wrap(target - self.body_yaw) * ease(rate, dt));
        let off = wrap(s.yaw - self.body_yaw);
        if off.abs() > NECK_HARD {
            self.body_yaw = wrap(s.yaw - off.signum() * NECK_HARD);
        }
        let ahead = match moving {
            Some(dir) => wrap(dir - self.body_yaw).cos(),
            None => self.ahead,
        };
        self.ahead = ahead;

        // Разгон и торможение по направлению корпуса: от них наклон и руки по инерции.
        let (sin, cos) = self.body_yaw.sin_cos();
        let fwd = -self.vel[0] * sin - self.vel[1] * cos;
        let raw = ((fwd - self.fwd) / dt).clamp(-40.0, 40.0);
        self.fwd = fwd;
        self.accel += (raw - self.accel) * ease(12.0, dt);
        let grounded = (1.0 - self.air) * (1.0 - self.swim);
        let lean = self.lean.step((self.accel * 0.03).clamp(-0.2, 0.2) * grounded, 60.0, 9.0, dt);
        let carry = self.carry.step((-self.accel * 0.05).clamp(-0.15, 0.4) * (1.0 - self.swim), 40.0, 5.0, dt);
        // Приземление: толчок пружины, тем сильнее, чем быстрее падал.
        if s.air {
            self.fall = (-self.vy).max(0.0);
        } else if self.was_air && !s.swim {
            self.land.v += (self.fall / 9.0).clamp(0.15, 1.0) * 8.0;
        }
        self.was_air = s.air;
        let land = self.land.step(0.0, 90.0, 12.0, dt).max(0.0);
        // Полёт: наклон по ходу, тем больше, чем быстрее (спиной вперёд — назад), догоняет плавно.
        self.fly += (f32::from(u8::from(s.fly)) - self.fly) * ease(4.0, dt);
        let tilt = (0.1 + 0.6 * (self.gait / 11.0).clamp(0.0, 1.0)) * ahead.clamp(-0.5, 1.0) - 0.04 * (self.vy / 6.0).clamp(-1.0, 1.0);
        self.tilt += (tilt - self.tilt) * ease(3.5, dt);
        // Удар: толчок пружины, вздрагивание гаснет за ~0,4 с.
        if self.hurt.is_some_and(|h| h != s.hurt) {
            self.flinch.v += 7.0;
        }
        self.hurt = Some(s.hurt);
        let flinch = self.flinch.step(0.0, 120.0, 14.0, dt);

        if self.gait > 0.25 || self.swim > 0.5 {
            let speed = self.gait;
            let rate = if self.swim > 0.5 { 3.0 + speed * 0.8 } else { 5.5 + speed * 1.45 };
            self.phase = (self.phase + dt * rate).rem_euclid(TAU);
        } else {
            // Остановился — шаг плавно доходит до нейтрали (обе ноги на земле).
            let target = (self.phase / PI).round() * PI;
            self.phase += (target - self.phase) * ease(6.0, dt);
        }
        Drive {
            pitch: self.pitch,
            twist: wrap(s.yaw - self.body_yaw),
            crouch: self.crouch,
            speed: self.gait,
            ahead,
            phase: self.phase,
            air: self.air,
            swim: self.swim,
            t: self.t,
            lean,
            carry,
            land,
            rise: (self.vy / 6.0).clamp(-1.0, 1.0),
            fly: self.fly,
            tilt: self.tilt,
            flinch,
        }
    }
}

// Что делает игрок (этап V, `visible`): рука с предметом, взмах, шаги. Правая рука — `arms[1]`.

/// Взмах длится столько секунд.
pub const SWING_SECS: f32 = 0.5;
/// Кисть: предмет повёрнут вокруг X относительно предплечья. −π/2 — рукоять поперёк предплечья,
/// −π — продолжает предплечье. Держит перед собой: рукоять вверх и чуть вперёд.
pub const HOLD_WRIST: f32 = -1.3;
/// Правая рука с предметом: плечо чуть вперёд, локоть согнут, предплечье смотрит вперёд-вниз.
const HOLD_SHOULDER: f32 = 0.15;
const HOLD_ELBOW: f32 = 0.7;
/// Ключи взмаха: (доля, плечо, локоть, кисть). Замах над головой, удар вперёд-вниз, назад к держанию.
pub const SWING_KEYS: [(f32, f32, f32, f32); 2] = [(0.35, 2.6, 0.5, -1.2), (0.55, 0.45, 0.25, -2.3)];

/// Правая рука держит предмет: меньше качается при ходьбе, предплечье вперёд. → (рука, кисть).
pub fn hold_arm(base: Arm) -> (Arm, f32) {
    (Arm { shoulder: HOLD_SHOULDER + 0.35 * base.shoulder, out: base.out, elbow: HOLD_ELBOW }, HOLD_WRIST)
}

/// Взмах правой рукой на доле `k` (0..1) от позы `base` с кистью `wrist` → (рука, кисть, наклон груди
/// вперёд). Вне 0..1 — без изменений.
pub fn swing_arm(base: Arm, wrist: f32, k: f32) -> (Arm, f32, f32) {
    if !(0.0..1.0).contains(&k) {
        return (base, wrist, 0.0);
    }
    let start = (0.0, base.shoulder, base.elbow, wrist);
    let end = (1.0, base.shoulder, base.elbow, wrist);
    let keys = [start, SWING_KEYS[0], SWING_KEYS[1], end];
    let i = keys.iter().rposition(|key| key.0 <= k).unwrap_or(0).min(keys.len() - 2);
    let (a, b) = (keys[i], keys[i + 1]);
    let s = smoothstep(a.0, b.0, k);
    let arm = Arm { shoulder: mix(a.1, b.1, s), out: base.out, elbow: mix(a.2, b.2, s) };
    // Корпус подаётся за ударом: больше всего — в момент удара.
    let lean = 0.18 * (1.0 - ((k - SWING_KEYS[1].0) / 0.25).abs()).max(0.0);
    (arm, mix(a.3, b.3, s), lean)
}

/// Между фазами шага `before` и `after` нога встала на землю (кончился перенос одной из ног).
pub fn footfall(before: f32, after: f32) -> bool {
    before.cos().signum() != after.cos().signum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swing_goes_up_then_strikes_and_returns() {
        let (base, wrist) = hold_arm(Arm { shoulder: 0.1, out: 0.08, elbow: -0.2 });
        assert!(base.elbow > 0.5, "предплечье с предметом смотрит вперёд");
        let at = |k: f32| swing_arm(base, wrist, k);
        assert_eq!(at(-0.1).0, base);
        assert_eq!(at(1.0).0, base);
        let up = at(SWING_KEYS[0].0).0;
        let hit = at(SWING_KEYS[1].0);
        assert!(up.shoulder > 2.4, "замах над головой: {up:?}");
        assert!(hit.0.shoulder < 0.8 && hit.2 > 0.15, "удар вперёд-вниз с наклоном: {hit:?}");
        // Плавно: соседние кадры не прыгают.
        let mut prev = at(0.0).0.shoulder;
        for n in 1..100 {
            let s = at(n as f32 / 100.0).0.shoulder;
            assert!((s - prev).abs() < 0.25, "рывок на {n}: {prev} → {s}");
            prev = s;
        }
    }

    #[test]
    fn footfalls_twice_per_cycle_and_none_standing() {
        let mut m = Motion::new(&Seen::default());
        let mut steps = 0;
        let mut x = 0.0;
        let mut ph = m.step(&Seen::default(), 0.016).phase;
        // 2 с ходьбы со скоростью 1,4 м/с.
        for _ in 0..125 {
            x += 1.4 * 0.016;
            let d = m.step(&Seen { pos: [x, 0.0, 0.0], ..Default::default() }, 0.016);
            steps += usize::from(footfall(ph, d.phase));
            ph = d.phase;
        }
        assert!((3..=8).contains(&steps), "шагов за 2 с: {steps}");
        // Стоит — фаза доходит до нейтрали без лишних шагов.
        let mut idle = 0;
        for _ in 0..200 {
            let d = m.step(&Seen { pos: [x, 0.0, 0.0], ..Default::default() }, 0.016);
            idle += usize::from(footfall(ph, d.phase));
            ph = d.phase;
        }
        assert!(idle <= 1, "стоя шагов: {idle}");
    }

    fn stand() -> Drive {
        Drive { ahead: 1.0, ..Default::default() }
    }

    #[test]
    fn ik_puts_foot_on_target() {
        for (f, u) in [(0.0, -0.67), (0.2, -0.6), (-0.15, -0.4), (0.07, -0.37), (0.3, -0.2)] {
            let (h, k) = leg_ik(f, u);
            let (x, y) = foot_at(h, k);
            assert!((x - f).abs() < 1e-3 && (y - u).abs() < 1e-3, "({f}, {u}) → ({x}, {y})");
            assert!(k <= 0.0, "колено гнётся только вперёд: {k}");
        }
        // Дальше ноги — вытянута в ту сторону.
        let (h, k) = leg_ik(0.0, -2.0);
        assert!(h.abs() < 0.05 && k.abs() < 0.05);
    }

    /// Высота низа стопы над землёй для ноги `i` позы `b`.
    fn foot_y(b: &Body, i: usize) -> f32 {
        let l = b.legs[i];
        let hip = l.hip + b.pelvis;
        b.pelvis_y + SIDES[i] * HIP_X * b.pelvis_roll.sin() + foot_at(hip, l.knee).1
    }

    #[test]
    fn feet_stay_on_ground_standing_and_crouching() {
        for crouch in [0.0, 0.5, 1.0] {
            let b = solve(&Drive { crouch, ..stand() });
            for i in 0..2 {
                assert!(foot_y(&b, i).abs() < 0.02, "присед {crouch}: стопа на {}", foot_y(&b, i));
            }
        }
        let low = solve(&Drive { crouch: 1.0, ..stand() });
        assert!(low.pelvis_y < HIP_Y - 0.25, "таз опустился");
        assert!(low.legs[0].knee < -1.0, "колени согнуты: {}", low.legs[0].knee);
        assert!(low.pelvis < -0.3, "корпус наклонился вперёд");
    }

    #[test]
    fn look_is_spread_over_spine_and_exact() {
        for pitch in [-1.2, -0.5, 0.0, 0.7, 1.3] {
            for crouch in [0.0, 1.0] {
                let b = solve(&Drive { pitch, crouch, ..stand() });
                let total = b.pelvis + b.waist + b.chest + b.neck + b.head;
                assert!((total - pitch).abs() < 0.03, "взгляд {pitch} присед {crouch}: голова смотрит на {total}");
            }
        }
        let up = solve(&Drive { pitch: 1.2, ..stand() });
        assert!(up.waist > 0.1 && up.chest > 0.2 && up.neck > 0.25, "смотрит вверх — спина отклоняется назад");
        assert!(up.head < 1.0, "голова не запрокидывается одна");
        let down = solve(&Drive { pitch: -1.2, ..stand() });
        assert!(down.waist < 0.0 && down.chest < 0.0, "смотрит вниз — сутулится");
    }

    #[test]
    fn walking_swings_and_running_swings_more() {
        let at = |speed: f32, phase: f32| solve(&Drive { speed, phase, ..stand() });
        let still = at(0.0, PI / 2.0);
        let walk = at(4.0, PI / 2.0);
        let run = at(8.5, PI / 2.0);
        assert!((still.legs[0].hip - still.legs[1].hip).abs() < 1e-4, "стоит ровно");
        let gap = |b: &Body| b.legs[0].hip - b.legs[1].hip;
        assert!(gap(&walk) > 0.3, "шаг: {}", gap(&walk));
        assert!(gap(&run) > gap(&walk) + 0.1, "бег шире");
        assert!(walk.arms[1].shoulder > 0.1 && walk.arms[0].shoulder < -0.1, "руки навстречу ногам");
        assert!(run.arms[0].elbow < walk.arms[0].elbow - 0.5, "на бегу локти согнуты");
        assert!(run.pelvis < walk.pelvis, "на бегу корпус вперёд");
        // Опорная нога на земле во всех фазах шага.
        for k in 0..16 {
            let b = at(4.0, k as f32 / 16.0 * TAU);
            assert!(foot_y(&b, 0).min(foot_y(&b, 1)) < 0.03, "фаза {k}: обе ноги в воздухе");
        }
    }

    #[test]
    fn nothing_extreme_anywhere() {
        let mut d = stand();
        for (i, speed) in [0.0, 2.0, 5.0, 9.0, 30.0].into_iter().enumerate() {
            for (j, pitch) in [-3.0, -1.4, 0.0, 1.4, 3.0].into_iter().enumerate() {
                for k in 0..8 {
                    d.speed = speed;
                    d.pitch = pitch;
                    d.phase = k as f32;
                    d.crouch = (i + j) as f32 % 2.0;
                    d.air = (k % 3) as f32 / 2.0;
                    d.swim = if k == 7 { 1.0 } else { 0.0 };
                    d.twist = (k as f32 - 4.0) * 0.6;
                    d.ahead = if k % 2 == 0 { 1.0 } else { -0.5 };
                    let b = solve(&d);
                    let all = [b.pelvis_y, b.pelvis, b.waist, b.chest, b.neck, b.head, b.head_yaw, b.neck_yaw, b.chest_yaw];
                    assert!(all.iter().all(|v| v.is_finite()), "{b:?}");
                    assert!(b.waist.abs() < 0.5 && b.chest.abs() < 0.5 && b.neck.abs() < 0.7 && b.head.abs() <= 1.3, "{b:?}");
                    assert!(b.head_yaw.abs() < 1.0 && b.neck_yaw.abs() < 0.6, "{b:?}");
                    for l in b.legs {
                        assert!(l.hip.is_finite() && l.knee > -2.6 && l.knee <= 0.01, "{l:?}");
                    }
                    for a in b.arms {
                        assert!(a.shoulder.abs() < 3.0 && a.elbow <= 0.05 && a.elbow > -2.0, "{a:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn body_follows_walk_and_turns_smoothly() {
        let mut m = Motion::new(&Seen { yaw: 0.0, ..Default::default() });
        // Стоит и чуть поворачивает голову — корпус на месте.
        let mut s = Seen { yaw: 0.5, ..Default::default() };
        for _ in 0..60 {
            m.step(&s, 1.0 / 60.0);
        }
        assert!(m.body_yaw.abs() < 1e-3, "{}", m.body_yaw);
        // Повернулся кругом: корпус догнал, но не рывком за кадр.
        s.yaw = PI - 0.1;
        let before = m.body_yaw;
        m.step(&s, 1.0 / 60.0);
        assert!(wrap(s.yaw - m.body_yaw).abs() <= NECK_HARD + 0.01);
        assert!(wrap(m.body_yaw - before).abs() < 1.9);
        for _ in 0..120 {
            m.step(&s, 1.0 / 60.0);
        }
        assert!(wrap(s.yaw - m.body_yaw).abs() <= NECK_MAX + 0.01);
        // Идёт вбок (стрейф вправо при взгляде вперёд): корпус развёрнут по ходу, но не дальше предела.
        let mut m = Motion::new(&Seen::default());
        let mut s = Seen::default();
        let mut d = Drive::default();
        for i in 0..120 {
            s.pos = [i as f32 * 0.07, 0.0, 0.0];
            d = m.step(&s, 1.0 / 60.0);
        }
        assert!((d.speed - 4.2).abs() < 0.2, "скорость {}", d.speed);
        assert!(wrap(m.body_yaw - yaw_of(1.0, 0.0)).abs() < 0.6, "корпус по ходу: {}", m.body_yaw);
        assert!(d.twist.abs() <= 1.11, "шея в пределе: {}", d.twist);
        // Пятится: корпус лицом к взгляду, шаг назад.
        let mut m = Motion::new(&Seen::default());
        let mut s = Seen::default();
        for i in 0..120 {
            s.pos = [0.0, 0.0, i as f32 * 0.05];
            d = m.step(&s, 1.0 / 60.0);
        }
        assert!(m.body_yaw.abs() < 0.05 && d.ahead < -0.9, "{} {}", m.body_yaw, d.ahead);
    }

    #[test]
    fn stopping_returns_legs_to_neutral() {
        let mut m = Motion::new(&Seen::default());
        let mut s = Seen::default();
        for i in 0..50 {
            s.pos = [0.0, 0.0, -i as f32 * 0.07];
            m.step(&s, 1.0 / 60.0);
        }
        let mut d = Drive::default();
        for _ in 0..180 {
            d = m.step(&s, 1.0 / 60.0);
        }
        assert!(d.speed < 0.05);
        assert!(d.phase.sin().abs() < 0.05, "ноги вместе: фаза {}", d.phase);
    }

    /// Шагов по 1/60 с: идёт со скоростью `v` м/с вперёд (к −Z), потом стоит. → позы за всё время.
    fn walk_then_stand(v: f32, walk: usize, stand: usize) -> Vec<Drive> {
        let mut m = Motion::new(&Seen::default());
        let mut s = Seen::default();
        let mut out = Vec::new();
        for i in 0..walk + stand {
            if i < walk {
                s.pos[2] -= v / 60.0;
            }
            out.push(m.step(&s, 1.0 / 60.0));
        }
        out
    }

    #[test]
    fn stopping_has_inertia() {
        let d = walk_then_stand(4.0, 90, 120);
        // Шаг не замирает сразу: через 0,1 с после остановки ноги ещё идут.
        assert!(d[96].speed > 1.0, "через 0,1 с скорость шага {}", d[96].speed);
        // Руки по инерции уходят вперёд, потом возвращаются; корпус отклоняется назад.
        let carry = d[90..130].iter().map(|x| x.carry).fold(0.0f32, f32::max);
        assert!(carry > 0.1, "руки вперёд: {carry}");
        assert!(d[90..130].iter().any(|x| x.lean < -0.05), "корпус назад при торможении");
        assert!(d.last().unwrap().carry.abs() < 0.02 && d.last().unwrap().lean.abs() < 0.02, "успокоился");
        // Разгон наклоняет вперёд.
        assert!(d[0..20].iter().any(|x| x.lean > 0.05), "разгон вперёд");
        // Поза с инерцией в пределах.
        for x in &d {
            let b = solve(x);
            assert!(b.arms.iter().all(|a| a.shoulder.is_finite() && a.shoulder.abs() < 1.5), "{b:?}");
        }
    }

    #[test]
    fn flying_leans_forward_and_hovering_barely() {
        let fly = |v: f32| {
            let mut m = Motion::new(&Seen { air: true, fly: true, ..Default::default() });
            let mut s = Seen { air: true, fly: true, ..Default::default() };
            let mut d = Drive::default();
            for _ in 0..240 {
                s.pos[2] -= v / 60.0;
                d = m.step(&s, 1.0 / 60.0);
            }
            (d, solve(&d))
        };
        let (fast, fb) = fly(10.0);
        let (still, sb) = fly(0.0);
        assert!(fast.fly > 0.95 && fast.tilt > 0.45, "быстрый полёт: {}", fast.tilt);
        assert!(still.tilt < 0.15, "висит: {}", still.tilt);
        // Таз наклонён вперёд, голова всё равно смотрит ровно (взгляд 0).
        assert!(fb.pelvis < sb.pelvis - 0.3, "{} {}", fb.pelvis, sb.pelvis);
        let look = fb.pelvis + fb.waist + fb.chest + fb.neck + fb.head;
        assert!(look.abs() < 0.05, "взгляд {look}");
        for b in [fb, sb] {
            assert!(b.legs.iter().all(|l| l.hip.is_finite() && l.knee.abs() < 1.0), "{b:?}");
        }
        // Без полёта наклона нет.
        let mut m = Motion::new(&Seen::default());
        let d = m.step(&Seen::default(), 1.0 / 60.0);
        assert!(d.fly == 0.0);
    }

    #[test]
    fn hurt_flinches_once_and_settles() {
        let mut m = Motion::new(&Seen { hurt: 5, ..Default::default() });
        let mut s = Seen { hurt: 5, ..Default::default() };
        let calm: Vec<f32> = (0..10).map(|_| m.step(&s, 1.0 / 60.0).flinch).collect();
        assert!(calm.iter().all(|f| f.abs() < 1e-4), "без удара не дёргается");
        s.hurt = 6;
        let d: Vec<Drive> = (0..60).map(|_| m.step(&s, 1.0 / 60.0)).collect();
        let peak = d.iter().map(|x| x.flinch).fold(0.0f32, f32::max);
        assert!((0.15..0.6).contains(&peak), "вздрогнул: {peak}");
        assert!(d.last().unwrap().flinch.abs() < 0.03, "успокоился за 1 с");
        let b = solve(&d.iter().copied().max_by(|a, b| a.flinch.total_cmp(&b.flinch)).unwrap());
        assert!(b.arms[0].out < -0.2 && b.arms[1].out > 0.2, "руки в стороны: {b:?}");
    }

    #[test]
    fn landing_dips_and_recovers() {
        let mut m = Motion::new(&Seen::default());
        let mut s = Seen { air: true, ..Default::default() };
        // Падает 0,5 с со скоростью 6 м/с, потом на земле.
        for _ in 0..30 {
            s.pos[1] -= 0.1;
            m.step(&s, 1.0 / 60.0);
        }
        let falling = m.step(&s, 1.0 / 60.0);
        assert!(falling.rise < -0.5, "падает: {}", falling.rise);
        s.air = false;
        let mut peak: f32 = 0.0;
        let mut last = Drive::default();
        for _ in 0..90 {
            last = m.step(&s, 1.0 / 60.0);
            peak = peak.max(last.land);
        }
        assert!(peak > 0.2, "присел при приземлении: {peak}");
        assert!(last.land < 0.02, "выпрямился: {}", last.land);
        let b = solve(&Drive { land: peak, ..stand() });
        assert!(b.pelvis_y < HIP_Y - 0.02, "таз проседает");
        for i in 0..2 {
            assert!(foot_y(&b, i).abs() < 0.02, "стопы на земле при приседе от приземления");
        }
    }
}

