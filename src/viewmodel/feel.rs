//! «Живой» удар поверх клипа: всё, что делает взмах похожим на руку человека, а не на шаблон.
//!
//! - Клип — сплайн (clip.rs), скорость на ключах непрерывна.
//! - Начало, стык и прерывание — инерциализация: разница поз И скоростей старого и нового движения
//!   гаснет критически затухающей кривой за `blend` с. Ни скачков позы, ни скачков скорости.
//! - Цепочка: плечо идёт с постоянным опережением `lead_arm`, предплечье — `lead_forearm`, кисть
//!   последней (постоянный сдвиг по времени гладкого сплайна — тоже гладкий).
//! - Хитстоп — не заморозка: часы клипа плавно замедляются до 5% и возвращаются (common.hitstop).
//! - Пружина поворота инструмента в кисти: голова отстаёт на разгоне и перелетает на остановке.
//! - Попадание: отдача против удара, сжатие руки, затухающая дрожь плеча — всё пружинами.
//!   По воздуху — без попадания, клип доходит до конца (естественный пронос).
//! - Разброс каждого удара и усталость; перенос веса тела и чуть-чуть камеры по ходу взмаха;
//!   в покое — медленная (< 2 Гц) дрожь кисти и перенос веса.
//!
//! Всё считает `Driver::step` — его зовёт рука в игре и он же даёт кадры для плёнки и графиков.

use super::TargetKind;
use super::clip::{ClipEvent, Common, RigDelta, RigPose, ToolAnim, ViewmodelClip};
use bevy::prelude::*;

/// Твёрдость цели: камень > дерево > земля > куст, воздух — 0 (нет попадания).
pub fn hardness(kind: TargetKind) -> f32 {
    match kind {
        TargetKind::Rock | TargetKind::Ore => 1.0,
        TargetKind::Tree => 0.65,
        TargetKind::Ground => 0.45,
        TargetKind::Bush => 0.2,
        TargetKind::None => 0.0,
    }
}

/// Идущий удар.
#[derive(Clone, Debug)]
pub struct Swing {
    pub clip: String,
    pub variation: usize,
    /// Время клипа, с (с учётом хитстопа) и длина, с.
    pub tau: f32,
    pub dur: f32,
    windup_end: f32,
    /// Разброс этого удара.
    rate: f32,
    amp: f32,
    roll: f32,
    offset: Vec3,
    lead: f32,
    /// Усталость: замах медленнее на долю `slow` и ниже на `low` м.
    slow: f32,
    low: f32,
    fired: u32,
    first: bool,
    /// Хитстоп: секунд с попадания и сколько держать замедление.
    stop: Option<(f32, f32)>,
    /// Попадание: твёрдость, поза в кадре удара, доля.
    hit: Option<(f32, RigPose, f32)>,
}

impl Swing {
    pub fn frac(&self) -> f32 {
        (self.tau / self.dur).clamp(0.0, 1.0)
    }

    pub fn done(&self) -> bool {
        self.tau >= self.dur
    }

    /// Идёт хитстоп (часы клипа замедлены).
    pub fn stopped(&self, common: &Common) -> bool {
        self.stop.is_some_and(|(since, hold)| since < common.hitstop.total(hold))
    }
}

/// Что вышло за кадр.
#[derive(Clone, Debug, Default)]
pub struct Frame {
    pub rig: RigPose,
    pub events: Vec<ClipEvent>,
    /// Сдвиг всей руки (перенос веса), м, оси камеры.
    pub body: Vec3,
    /// Доворот камеры за взмахом (yaw влево, pitch вверх), радианы.
    pub camera: Vec2,
    /// Угловые скорости, °/с: плечо, инструмент в мире (камере), кисть (инструмент относительно руки).
    pub arm_speed: f32,
    pub tool_speed: f32,
    pub wrist_speed: f32,
    /// Скорость кулака, м/с (тычок — это в основном движение вперёд, а не поворот).
    pub grip_speed: f32,
    /// Попали в этом кадре.
    pub hit: bool,
}

/// Какая доля опережения плеча сдвигает голову (подобрано тестом impact_on_crosshair_with_feel).
pub const IMPACT_LEAD: f32 = 1.0;

/// Инерциализация: остаток разницы старого и нового движения и его скорость в начале.
#[derive(Clone, Copy, Debug)]
struct Blend {
    x: RigDelta,
    v: RigDelta,
    t: f32,
    /// За сколько секунд остаток гаснет полностью.
    secs: f32,
}

impl Blend {
    /// Остаток через `t` с: (x + v·t)·(1 − s(t/secs)), s — smootherstep. В начале скорость = v и
    /// ускорение без скачка (у s первая и вторая производные в 0 равны нулю), ровно к `secs` — ноль.
    fn at(&self) -> RigDelta {
        let u = (self.t / self.secs).clamp(0.0, 1.0);
        let k = 1.0 - u * u * u * (u * (u * 6.0 - 15.0) + 10.0);
        self.x.mad(1.0, &self.v, self.t).scaled(k)
    }
}

/// Состояние руки с клипами.
#[derive(Clone, Debug, Default)]
pub struct Driver {
    pub run: Option<Swing>,
    /// Сколько ударов начато (для чередования вариантов).
    pub count: usize,
    /// Сколько секунд рука без удара (для сброса чередования).
    pub since_end: f32,
    seed: u32,
    time: f32,
    /// Усталость 0..1.
    tired: f32,
    /// Последняя целевая поза (без пружин) и её скорость — с них вливается следующее движение.
    pub last: RigPose,
    last_vel: RigDelta,
    have_last: bool,
    blend: Option<Blend>,
    /// Пружина инструмента: показанный поворот в осях камеры и угловая скорость.
    tool_q: Option<Quat>,
    tool_w: Vec3,
    /// Отдача (вектор поворота у плеча, рад), сжатие руки (м) и дрожь плеча (м), с их скоростями.
    recoil: Vec3,
    recoil_v: Vec3,
    push: Vec3,
    push_v: Vec3,
    shake: Vec3,
    shake_v: Vec3,
    vel: Vec3,
    prev_head: Option<Vec3>,
    prev_grip: Option<Vec3>,
    want_prev: Option<Quat>,
    body_s: Vec3,
    cam_s: Vec2,
    prev: Option<(Quat, Quat, Quat)>,
}

fn rand(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*seed >> 8) as f32 / (1u32 << 24) as f32
}

fn sym(seed: &mut u32) -> f32 {
    rand(seed) * 2.0 - 1.0
}

/// Медленный гладкий шум для дрожи кисти: сумма несоизмеримых синусов 0,6–1,6 Гц, −1..1.
fn noise(t: f32, k: f32) -> f32 {
    ((t * 4.1 + k).sin() * 0.5 + (t * 6.3 + k * 2.1).sin() * 0.3 + (t * 9.7 + k * 3.7).sin() * 0.2).clamp(-1.0, 1.0)
}

/// Скорость позы: (b − a) / dt.
fn rate_of(a: &RigPose, b: &RigPose, dt: f32) -> RigDelta {
    b.delta(a).scaled(1.0 / dt.max(1e-5))
}

impl Driver {
    pub fn with_seed(seed: u32) -> Driver {
        Driver { seed, ..default() }
    }

    /// Поза клипа в момент `tau` с этого удара: цепочка (плечо и предплечье с опережением), разброс,
    /// усталость. Без пружин, отдачи и вливания.
    fn pose_at(run: &Swing, c: &ViewmodelClip, anim: &ToolAnim, common: &Common, tau: f32) -> RigPose {
        let f = (tau / run.dur).clamp(0.0, 1.0);
        let lead = run.lead * common.feel.chain / run.dur;
        let (la, lf) = (anim.feel.lead_arm * lead, anim.feel.lead_forearm * lead);
        let a = c.sample((f + la).min(1.0), &anim.rest, run.amp);
        let m = c.sample((f + lf).min(1.0), &anim.rest, run.amp);
        let w = c.sample(f, &anim.rest, run.amp);
        let mut rig = RigPose { arm_pos: a.arm_pos, arm_rot: a.arm_rot, tool_pos: m.tool_pos, tool_rot: w.tool_rot, scale: w.scale };
        // Разброс: смещение и крен этого удара по огибающей sin²(πf) (в начале и в конце без скачка
        // скорости), усталость — ниже на замахе.
        let env = (f * std::f32::consts::PI).sin().powi(2);
        rig.arm_pos += run.offset * env;
        if run.windup_end > 0.0 && f < run.windup_end + 0.1 {
            let w = (f / (run.windup_end + 0.1) * std::f32::consts::PI).sin().powi(2);
            rig.arm_pos.y -= run.low * w;
        }
        rig.tool_rot *= Quat::from_rotation_y(run.roll.to_radians() * env);
        rig
    }

    /// Влиться в новое движение, которое сейчас в позе `to` со скоростью `to_v`, за `secs` с.
    fn blend_into(&mut self, to: &RigPose, to_v: &RigDelta, secs: f32) {
        if !self.have_last {
            return;
        }
        self.blend = Some(Blend {
            x: self.last.delta(to),
            v: self.last_vel.mad(1.0, to_v, -1.0),
            t: 0.0,
            secs: secs.max(0.01),
        });
    }

    /// Начать удар `name` (разброс и усталость считаются здесь).
    pub fn start(&mut self, anim: &ToolAnim, name: &str, common: &Common) {
        let Some(c) = anim.clips.get(name) else {
            return;
        };
        let mix = common.feel;
        let v = mix.variation;
        let s = &mut self.seed;
        let rate = 1.0 + 0.06 * sym(s) * v;
        let amp = anim.amplitude * (1.0 + 0.08 * sym(s) * v);
        let roll = 3.0 * sym(s) * v;
        let offset = Vec3::new(0.02 * sym(s), 0.025 * sym(s), 0.01 * sym(s)) * v;
        let lead = 1.0 + 0.25 * sym(s) * v;
        let tired = self.tired * mix.fatigue;
        let speed = (anim.speed * anim.feel.swing_speed).max(0.05);
        let run = Swing {
            clip: name.to_string(),
            variation: self.count,
            tau: 0.0,
            dur: (c.duration / speed).max(0.05),
            windup_end: c.windup_end(),
            rate,
            amp,
            roll,
            offset,
            lead,
            slow: 0.07 * tired,
            low: 0.025 * tired,
            fired: 0,
            first: true,
            stop: None,
            hit: None,
        };
        // Вливаемся в клип из текущей позы и скорости руки.
        let h = 1.0 / 480.0;
        let p0 = Self::pose_at(&run, c, anim, common, 0.0);
        let p1 = Self::pose_at(&run, c, anim, common, h * rate);
        self.blend_into(&p0, &rate_of(&p0, &p1, h), c.blend / rate);
        self.run = Some(run);
        self.count += 1;
        // Каждый удар подряд прибавляет усталости, за ~10 ударов — полная.
        self.tired = (self.tired + 0.1).min(1.0);
        self.since_end = 0.0;
    }

    /// Осмотр на H: как удар, но без усталости и счёта ударов, размах ровно 1 (обороты больше 180°
    /// при другом размахе пошли бы не туда), скорость ±8%.
    pub fn start_inspect(&mut self, anim: &ToolAnim, name: &str, common: &Common) {
        let (tired, count) = (self.tired, self.count);
        self.start(anim, name, common);
        self.tired = tired;
        self.count = count;
        let v = common.feel.variation;
        let k = 1.0 + 0.08 * sym(&mut self.seed) * v;
        if let Some(run) = self.run.as_mut() {
            run.amp = anim.amplitude;
            run.rate = k;
            run.roll *= 0.5;
        }
    }

    /// Прервать клип: рука плавно (за `secs`) возвращается в покой из текущей позы и скорости.
    pub fn cancel(&mut self, anim: &ToolAnim, secs: f32) {
        if self.run.take().is_some() {
            self.blend_into(&anim.rest.pose(), &RigDelta::default(), secs);
        }
    }

    /// Шаг на `dt`. `hard` — твёрдость того, что под прицелом (0 — воздух), `head` — голова
    /// инструмента в осях ToolPivot (для переноса веса по направлению взмаха).
    pub fn step(&mut self, dt: f32, anim: &ToolAnim, common: &Common, hard: f32, head: Vec3) -> Frame {
        self.time += dt;
        let feel = anim.feel;
        let mix = common.feel;
        let inertia = feel.inertia();
        let mut out = Frame::default();
        let mut target = anim.rest.pose();
        let mut env = 0.0;
        let mut done = false;
        let mut impulse = None;
        if let Some(run) = self.run.as_mut()
            && let Some(c) = anim.clips.get(&run.clip)
        {
            let before = if run.first { -1.0 } else { run.frac() };
            run.first = false;
            // Часы клипа: разброс, усталый замах медленнее, хитстоп — плавное замедление.
            let mut rate = run.rate;
            if run.frac() < run.windup_end {
                rate *= 1.0 - run.slow;
            }
            if let Some((since, hold)) = run.stop.as_mut() {
                // Множитель в середине кадра: одинаково при 60 и 240 FPS.
                rate *= common.hitstop.scale(*since + dt * 0.5, *hold);
                *since += dt;
            }
            run.tau += dt * rate;
            let after = run.frac();
            // Событие — в кадре, ближайшем к его доле (а не в первом после неё): удар не опаздывает на кадр.
            let half = 0.5 * dt * run.rate / run.dur;
            // Плечо идёт с опережением (цепочка), и голова проходит точку удара раньше доли клипа —
            // событие удара сдвигается на ту же долю, чтобы попадание было, когда голова у прицела.
            let early = IMPACT_LEAD * anim.feel.lead_arm * run.lead * mix.chain / run.dur;
            for (i, (at, ev)) in c.events.iter().enumerate().take(32) {
                let at = &if *ev == ClipEvent::ImpactFrame { (*at - early).max(0.0) } else { *at };
                let bit = 1u32 << i;
                if run.fired & bit == 0 && *at > before && (*at <= after + half || after >= 1.0) {
                    run.fired |= bit;
                    out.events.push(ev.clone());
                }
            }
            let f = run.frac();
            let mut rig = Self::pose_at(run, c, anim, common, run.tau);
            if out.events.contains(&ClipEvent::ImpactFrame) && hard > 0.0 {
                if mix.impact > 0.0 {
                    let hs = common.hitstop;
                    run.stop = Some((0.0, hs.hold + (hs.hold_hard - hs.hold) * hard));
                }
                run.hit = Some((hard, rig, f));
                impulse = Some(hard);
                out.hit = true;
            }
            // После попадания по твёрдому инструмент не пролетает сквозь цель: держится у точки удара
            // и плавно уходит (вес гаснет гладко, без скачка).
            if let Some((h, pose, at)) = run.hit {
                let s = ((f - at) / (1.0 - at).max(1e-3)).clamp(0.0, 1.0);
                let w = (h * feel.stick * mix.impact * (1.0 - s) * (1.0 - s) * (1.0 - s)).clamp(0.0, 1.0);
                rig = rig.lerp(&pose, w);
            }
            env = (f * std::f32::consts::PI).sin().powi(2);
            target = rig;
            done = run.done();
        }
        if done {
            self.run = None;
        }
        if self.run.is_none() {
            self.since_end += dt;
            // 2,5 с без ударов — усталость проходит.
            if self.since_end > 2.5 {
                self.tired = (self.tired - dt * 0.8).max(0.0);
            }
        }
        // Вливание: остаток разницы со старым движением гаснет.
        if let Some(b) = self.blend.as_mut() {
            b.t += dt;
            let off = b.at();
            target = target.plus(&off);
            if b.t >= b.secs {
                self.blend = None;
            }
        }
        if self.have_last && dt > 0.0 {
            self.last_vel = rate_of(&self.last, &target, dt);
        }
        self.last = target;
        self.have_last = true;
        let mut rig = target;

        // Покой: медленная дрожь кисти (0,2–0,5°) и перенос веса. Во время удара почти нет.
        let calm = 1.0 - env;
        let tremor = common.layers.tremor * calm;
        if tremor > 0.0 {
            let t = self.time;
            let d = 0.35f32.to_radians() * tremor;
            rig.tool_rot = Quat::from_euler(EulerRot::YXZ, noise(t, 0.0) * d, noise(t, 5.0) * d, noise(t, 9.0) * d * 0.6) * rig.tool_rot;
        }
        let shift = common.layers.weight_shift * calm;
        if shift > 0.0 {
            let t = self.time;
            rig.arm_pos += Vec3::new((t * 0.55).sin() * 0.004, (t * 0.37 + 1.0).sin() * 0.003, (t * 0.29).sin() * 0.003) * shift;
        }

        // Попадание: отдача против направления удара (у плеча), сжатие руки к телу, дрожь плеча.
        if let Some(h) = impulse {
            let k = h * mix.impact;
            let axis = self.tool_w.normalize_or_zero();
            // Пик отдачи ≈ recoil·√инерции градусов: скорость пружины = угол · ω.
            let w = 6.0 * std::f32::consts::TAU;
            self.recoil_v -= axis * feel.recoil.to_radians() * inertia.sqrt() * k * w * 0.9;
            self.push_v += Vec3::new(0.0, 0.0, 0.035) * k * inertia.sqrt() * 30.0;
            let s = &mut self.seed;
            let dir = Vec3::new(sym(s), sym(s), sym(s) * 0.5).normalize_or(Vec3::Y);
            self.shake_v += dir * 0.004 * k * 14.0 * std::f32::consts::TAU;
            // Инструмент в кисти тоже теряет скорость.
            self.tool_w *= 1.0 - 0.7 * k;
        }
        spring3(&mut self.recoil, &mut self.recoil_v, Vec3::ZERO, 6.0 / inertia.sqrt().max(0.5), 0.38, dt);
        spring3(&mut self.push, &mut self.push_v, Vec3::ZERO, 7.0, 0.5, dt);
        // Дрожь — затухающее колебание 14 Гц, а не шум: на пиксельной картинке не мельтешит.
        spring3(&mut self.shake, &mut self.shake_v, Vec3::ZERO, 14.0, 0.3, dt);
        rig.arm_rot = Quat::from_scaled_axis(self.recoil.clamp_length_max(0.35)) * rig.arm_rot;
        rig.arm_pos += self.push.clamp_length_max(0.06) + self.shake.clamp_length_max(0.01);

        // Пружина инструмента в кисти: показанный поворот догоняет целевой (в осях камеры).
        // Затухание — по разнице скоростей с целью: при ровном вращении голова не отстаёт,
        // на разгоне отстаёт, на остановке перелетает и качается.
        let want = rig.arm_rot * rig.tool_rot;
        let want_w = match self.want_prev {
            Some(p) if dt > 0.0 => super::clip::log(want * p.inverse()) / dt,
            _ => Vec3::ZERO,
        };
        // Внутри кадра цель идёт от прошлой позы к новой ровно (а не стоит весь кадр и прыгает):
        // пружина ведёт себя одинаково при 60 и 240 FPS.
        let want_from = self.want_prev.unwrap_or(want);
        self.want_prev = Some(want);

        let stiff = mix.spring > 0.0 && feel.spring_hz > 0.0;
        let q = match self.tool_q {
            Some(q) if stiff => {
                let hz = feel.spring_hz / inertia.sqrt().max(0.5) / mix.spring.max(0.05);
                let wn = hz * std::f32::consts::TAU;
                let n = (dt / 0.002).ceil().max(1.0) as usize;
                let h = dt / n as f32;
                let mut q = q;
                for k in 0..n {
                    let u = (k + 1) as f32 / n as f32;
                    let goal = want_from.slerp(want, u);
                    // Скорость цели — средняя за этот кадр (с задержкой на полкадра от прошлого кадра
                    // путь при 60 FPS заметно отставал от 240).
                    let goal_w = want_w;
                    let err = super::clip::log(goal * q.inverse());
                    let acc = err * wn * wn + (goal_w - self.tool_w) * 2.0 * feel.spring_damp * wn;
                    self.tool_w += acc * h;
                    q = (Quat::from_scaled_axis(self.tool_w * h) * q).normalize();
                }
                // Мягкий предел отставания (tanh), без жёсткого упора и излома.
                let ang = q.angle_between(want);
                let max = 25f32.to_radians();
                if ang > 1e-4 {
                    let soft = max * (ang / max).tanh();
                    q = want.slerp(q, soft / ang);
                }
                q
            }
            _ => {
                self.tool_w = want_w;
                want
            }
        };
        self.tool_q = Some(q);
        rig.tool_rot = rig.arm_rot.inverse() * q;

        // Скорости для графиков.
        if let Some((pa, pt, pw)) = self.prev
            && dt > 0.0
        {
            out.arm_speed = rig.arm_rot.angle_between(pa).to_degrees() / dt;
            out.tool_speed = q.angle_between(pt).to_degrees() / dt;
            out.wrist_speed = rig.tool_rot.angle_between(pw).to_degrees() / dt;
        }
        self.prev = Some((rig.arm_rot, q, rig.tool_rot));

        // Тело участвует: вся рука чуть смещается и камера чуть доворачивается по ходу головы.
        let grip = rig.to_camera(Vec3::ZERO);
        if let Some(p) = self.prev_grip
            && dt > 0.0
        {
            out.grip_speed = (grip - p).length() / dt;
        }
        self.prev_grip = Some(grip);
        let head_now = rig.to_camera(head);
        if let Some(p) = self.prev_head
            && dt > 0.0
        {
            let v = (head_now - p) / dt;
            self.vel += (v - self.vel) * (1.0 - (-12.0 * dt).exp());
        }
        self.prev_head = Some(head_now);
        // Сила — по скорости головы (медленное движение почти не двигает тело и камеру), и всё
        // сглажено: камера не дёргается от каждой мелочи в анимации.
        let k = (self.vel.length() / 6.0).min(1.0) * env;
        let dir = self.vel.normalize_or_zero() * k;
        let body = Vec3::new(dir.x, dir.y * 0.5, dir.z.min(0.0) * 0.5) * feel.body * mix.body;
        let cam = Vec2::new(-dir.x, dir.y * 0.5) * feel.camera.to_radians() * mix.camera;
        let a = 1.0 - (-5.0 * dt).exp();
        self.body_s += (body - self.body_s) * a;
        self.cam_s += (cam - self.cam_s) * a;
        out.body = self.body_s;
        out.camera = self.cam_s;
        out.rig = rig;
        out
    }
}

/// Пружина для вектора (к цели `to`): частота `hz`, затухание `damp`; полунеявный шаг ≤ 4 мс.
fn spring3(x: &mut Vec3, v: &mut Vec3, to: Vec3, hz: f32, damp: f32, dt: f32) {
    let w = hz * std::f32::consts::TAU;
    let n = (dt / 0.004).ceil().max(1.0) as usize;
    let h = dt / n as f32;
    for _ in 0..n {
        let a = (to - *x) * w * w - *v * 2.0 * damp * w;
        *v += a * h;
        *x += *v * h;
    }
}

/// Кадры одного удара на 60 FPS: 0,1 с покоя, удар, 0,35 с после (для плёнки и графиков).
/// `hard` — твёрдость цели (0 — по воздуху), `seed` — разброс.
pub fn simulate(anim: &ToolAnim, common: &Common, clip: &str, seed: u32, hard: f32, head: Vec3, warm: usize) -> Vec<Frame> {
    simulate_fps(anim, common, clip, seed, hard, head, warm, 60.0)
}

/// То же на любой частоте кадров (проверка, что путь одинаков при 60, 144 и 240 FPS).
#[allow(clippy::too_many_arguments)]
pub fn simulate_fps(anim: &ToolAnim, common: &Common, clip: &str, seed: u32, hard: f32, head: Vec3, warm: usize, fps: f32) -> Vec<Frame> {
    let dt = 1.0 / fps;
    let mut d = Driver::with_seed(seed);
    let mut out = Vec::new();
    for _ in 0..(0.1 * fps) as usize {
        d.step(dt, anim, common, 0.0, head);
    }
    // `warm` ударов до этого (усталость, сдвиг разброса), каждый до конца.
    for _ in 0..warm {
        d.start(anim, clip, common);
        while d.run.is_some() {
            d.step(dt, anim, common, 0.0, head);
        }
    }
    if clip.starts_with("inspect") {
        d.start_inspect(anim, clip, common);
    } else {
        d.start(anim, clip, common);
    }
    let mut tail = 0;
    let tail_n = (0.35 * fps) as usize;
    while tail < tail_n {
        out.push(d.step(dt, anim, common, hard, head));
        if d.run.is_none() {
            tail += 1;
        }
        if out.len() as f32 > 10.0 * fps {
            break;
        }
    }
    out
}

/// Цепочка ударов подряд (клик в очередь): каждый следующий начинается с доли `recover`
/// прошлого. Для проверки стыков.
#[cfg(test)]
pub fn simulate_chain(anim: &ToolAnim, common: &Common, clips: &[&str], seed: u32, head: Vec3, fps: f32) -> Vec<Frame> {
    let dt = 1.0 / fps;
    let mut d = Driver::with_seed(seed);
    let mut out = Vec::new();
    for _ in 0..(0.1 * fps) as usize {
        out.push(d.step(dt, anim, common, 0.0, head));
    }
    for name in clips {
        d.start(anim, name, common);
        let from = anim.clips.get(*name).map_or(1.0, |c| c.recover.unwrap_or(1.0).max(c.cancel.min(1.0)));
        loop {
            out.push(d.step(dt, anim, common, 0.0, head));
            match d.run.as_ref() {
                Some(r) if r.frac() < from => {}
                _ => break,
            }
        }
    }
    for _ in 0..(0.5 * fps) as usize {
        out.push(d.step(dt, anim, common, 0.0, head));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Tool;

    #[test]
    fn swings_end_at_rest_and_differ() {
        let lib = super::super::AnimLibrary::embedded();
        for tool in [Tool::Axe, Tool::Sword, Tool::Pickaxe, Tool::Scythe, Tool::Hammer] {
            let anim = lib.get(tool).expect("клипы");
            for name in anim.clip_names() {
                let a = simulate(anim, &lib.common, &name, 1, 0.0, Vec3::Y * 0.4, 0);
                let b = simulate(anim, &lib.common, &name, 2, 0.0, Vec3::Y * 0.4, 0);
                let rest = anim.rest.pose();
                let end = a.last().expect("кадры").rig;
                assert!(end.arm_rot.angle_between(rest.arm_rot).to_degrees() < 3.0, "{tool:?} {name}: не вернулся");
                assert!(a.iter().any(|f| f.events.contains(&ClipEvent::ImpactFrame)) || anim.clips[&name].impact().is_none());
                // Два удара подряд не копия друг друга.
                let n = a.len().min(b.len());
                let diff = (0..n).map(|i| a[i].rig.arm_rot.angle_between(b[i].rig.arm_rot)).fold(0.0f32, f32::max);
                assert!(diff.to_degrees() > 1.0, "{tool:?} {name}: удары одинаковые");
            }
        }
    }

    /// Следы и скорости всех клипов без запуска игры: target/anim_sheets/sim (графики —
    /// `python tools/anim_plots.py target/anim_sheets/sim target/anim_sheets/plots`).
    /// cargo test --release dump_sims -- --ignored --nocapture
    #[test]
    #[ignore]
    fn dump_sims() {
        use crate::inventory::Item;
        let lib = super::super::AnimLibrary::embedded();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/anim_sheets/sim");
        for (item, tool, id) in super::super::SWING_TOOLS {
            let anim = lib.get(tool).expect("клипы");
            println!("{id}: голова {:?}", crate::hands::tool_head(item, Some(anim)));
            // «pure_» — чистый клип без живости (для проверки самих поз).
            let mut pure = lib.common;
            pure.feel = super::super::clip::FeelMix { chain: 0.0, spring: 0.0, impact: 0.0, variation: 0.0, fatigue: 0.0, body: 0.0, camera: 0.0 };
            pure.layers.tremor = 0.0;
            pure.layers.weight_shift = 0.0;
            for name in anim.clip_names().into_iter().filter(|n| !n.starts_with("inspect")) {
                super::super::write_sim(&dir, id, item, anim, &lib.common, &name, 16.0 / 9.0);
                super::super::write_sim(&dir, &format!("pure_{id}"), item, anim, &pure, &name, 16.0 / 9.0);
                for fps in [60.0, 144.0, 240.0] {
                    super::super::write_motion(&dir, id, item, anim, &lib.common, &name, fps);
                }
            }
            let _ = Item::Axe;
        }
    }

    #[test]
    fn hit_on_rock_slows_and_recoils() {
        let lib = super::super::AnimLibrary::embedded();
        let anim = lib.get(Tool::Pickaxe).expect("кирка");
        let air = simulate(anim, &lib.common, "overhead", 3, 0.0, Vec3::Y * 0.4, 0);
        let rock = simulate(anim, &lib.common, "overhead", 3, 1.0, Vec3::Y * 0.4, 0);
        assert!(rock.iter().any(|f| f.hit));
        assert!(!air.iter().any(|f| f.hit));
        // Хитстоп удлиняет удар примерно на время замедления.
        assert!(rock.len() > air.len() + 3, "хитстоп не удлинил удар: {} против {}", rock.len(), air.len());
    }

    #[test]
    fn hitstop_ramps_smoothly() {
        let hs = super::super::clip::Hitstop::default();
        assert!((hs.scale(0.0, 0.05) - 1.0).abs() < 1e-5);
        assert!((hs.scale(0.04, 0.05) - hs.slow).abs() < 1e-5);
        assert!((hs.scale(hs.total(0.05) + 0.01, 0.05) - 1.0).abs() < 1e-5);
        let mut prev = 1.0;
        for i in 1..200 {
            let s = hs.scale(i as f32 * 0.001, 0.05);
            assert!((s - prev).abs() < 0.08, "скачок часов на {i} мс");
            prev = s;
        }
    }
}
