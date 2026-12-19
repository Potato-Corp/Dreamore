//! Еда от первого лица: анимация, укусы по модели, частицы, съедание.
//!
//! Заметка об устройстве:
//! * Движения — таблицы `eating_clips.rs`. Здесь `EatingAnimator` (чистый автомат с тестами) и системы.
//! * Фазы: Raise → (Anticipate → Bite → Chew) × n → Swallow → Lower. Ключи и события строятся в `start`
//!   (xorshift32: то же зерно — то же движение) и растянуты ровно до `eat_time`. Между ключами Эрмит
//!   с касательными Бесселя (ограниченными); резкий стоп только у ключа укуса. Жевание — добавочная волна.
//! * Позу пишет единственная система `hands::animate`: после позы инструментов отдаёт прежнюю позу
//!   в `set_existing` и смешивает с `EatPose` по `weight` (`Eating::apply`). Еда — не инструмент, поэтому
//!   подключена в ветке «предмет в кулаке»; при прятанье руки и смене предмета — `reset`.
//! * Ввод прежний: ПКМ один раз (как ела ламинария). Длительности раньше не было — берётся `eat_time`
//!   из таблицы (или своя у предмета, `Food::secs`).
//! * Эффект только на `Done` (конец глотка): `effects` проверяет, что предмет ещё в руке, прибавляет
//!   голод и снимает одну штуку. Отмена ничего не тратит. После `Done` — только опускание.
//! * Предмет в руке — воксельная модель (`Vox`), поэтому укус — удалённые клетки и новый меш; меши стадий
//!   строятся один раз. У рыбы под мясом лежит скелет: открывается с каждым укусом. Иконки и мир не трогаем.
//! * После последнего укуса модель скрыта, после `Done` рука уходит вниз за следующей штукой (`refill`).
//! * Частицы — запас кубиков на слое камеры руки, без прозрачности; пар тает размером.
//! * Камера: добавка через `death_system::ExtraCameraOffset` (тот же механизм, что у удара при падении).
//! * Звуков эффектов в игре нет: крючок — сообщения `EatSound` (id из таблицы) и `EatEventMsg`.
//! * Отладка (debug): Numpad 6 — следующий вид еды без траты предмета, фазы в лог.
//!   Снимок: DREAMORE_EAT="bread 1.2" (вид, секунда, на которой замереть).

use super::eating_clips as data;
use crate::hands::geo::Rgb;
use crate::hands::voxel::Vox;
use crate::inventory::Item;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

// ---------- типы таблиц ----------

pub type P = [f32; 9];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum FoodAnimKind {
    Bread,
    Fish,
    Kelp,
    #[allow(dead_code)] // ягод и орехов пока нет
    Pop,
    #[allow(dead_code)] // бутылок и супов пока нет
    Drink,
    #[default]
    Generic,
}

impl FoodAnimKind {
    #[cfg(any(test, debug_assertions))]
    pub const ALL: [FoodAnimKind; 6] = [Self::Bread, Self::Fish, Self::Kelp, Self::Pop, Self::Drink, Self::Generic];

    fn index(self) -> usize {
        match self {
            Self::Bread | Self::Generic => 0,
            Self::Fish => 1,
            Self::Kelp => 2,
            Self::Pop => 3,
            Self::Drink => 4,
        }
    }

    pub fn clip(self) -> &'static FoodClip {
        &data::CLIPS[self.index()]
    }
}

/// Еда: сколько голода, какая анимация, своя длительность (None — из таблицы).
#[derive(Clone, Copy, Debug)]
pub struct Food {
    pub hunger: f32,
    pub anim: FoodAnimKind,
    pub secs: Option<f32>,
}

#[derive(Clone, Copy, Debug)]
pub struct ChewAmp {
    pub y: f32,
    pub pitch: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Wobble {
    pub degrees: f32,
    pub hz: f32,
    pub damping: f32,
}

/// Отброс остатка: замах рукой и полёт предмета за кадр.
#[derive(Clone, Copy, Debug)]
pub struct Flick {
    pub secs: f32,
    pub windup_secs: f32,
    pub windup: P,
    pub throw: [f32; 3],
    pub spin: f32,
}

#[derive(Clone, Copy, Debug)]
pub enum Cut {
    Sphere { c: [f32; 3], r: f32 },
    /// Остаётся только выше этой доли высоты.
    Above(f32),
    All,
}

#[derive(Clone, Copy, Debug)]
pub struct Feedback {
    pub chew_y: f32,
    pub swallow_dip: f32,
    pub swallow_secs: f32,
    /// Запрокинуть голову на глотке, градусы.
    pub sip_tilt: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct FoodClip {
    pub eat_time: f32,
    pub bites: usize,
    pub raise: f32,
    pub anticipate_secs: f32,
    pub bite_secs: f32,
    pub chew_hz: f32,
    pub chew_cycles: (u32, u32),
    pub swallow_secs: f32,
    pub lower: f32,
    pub mouth: P,
    pub raise_dip: P,
    pub raise_mid: P,
    pub overshoot: P,
    pub anticipate: P,
    pub bite: P,
    pub tear: P,
    pub side: P,
    pub per_bite: P,
    pub swallow: P,
    pub lower_dip: P,
    pub chew: ChewAmp,
    pub wobble: Option<Wobble>,
    pub flick: Option<Flick>,
    pub cuts: &'static [Cut],
    pub inner: Option<Rgb>,
    pub skeleton: bool,
    /// Поворот модели в рамке предмета и точка хвата в осях модели, м.
    pub model_euler: [f32; 3],
    pub pivot: [f32; 3],
    pub scale: f32,
    pub crumbs: &'static [Rgb],
    pub crumb_count: (u32, u32),
    /// Секунды от начала: когда выпустить пар, когда капнуть.
    pub steam: &'static [f32],
    pub drops: &'static [f32],
    pub camera: Feedback,
    /// Укус, жевок, глоток, конец.
    pub sounds: [&'static str; 4],
}

// ---------- автомат ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EatEvent {
    Bite(usize),
    ChewTick,
    Swallow,
    Done,
    Cancelled,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Raise,
    Anticipate(usize),
    Bite(usize),
    Chew(usize),
    Swallow,
    Lower,
}

#[derive(Clone, Copy, Debug)]
pub struct EatPose {
    /// Точка хвата и поворот предмета (у рыбы в конце — уже летит).
    pub item_pos: Vec3,
    pub item_rot: Quat,
    /// Где кулак: совпадает с `item_pos`, пока предмет не отпустили.
    pub hand_pos: Vec3,
    pub hand_rot: Quat,
}

#[derive(Clone, Debug, Default)]
pub struct EatOutput {
    pub pose: Option<EatPose>,
    pub weight: f32,
    pub events: Vec<EatEvent>,
    /// Сколько укусов уже съедено.
    pub bite_stage: f32,
    /// Остаток улетел за кадр.
    pub flicked: bool,
    /// Добавка камеры: высота (м) и тангаж (рад).
    pub camera: Vec2,
}

#[derive(Clone, Copy)]
struct Key {
    t: f32,
    c: P,
    /// Контакт: после ключа скорость обрывается.
    stop: bool,
}

fn add(a: P, b: P, k: f32) -> P {
    std::array::from_fn(|i| a[i] + b[i] * k)
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// 0..1 с мягкими краями и ровной серединой: пик скорости 1,25 (у `smooth` — 1,5).
fn glide(x: f32) -> f32 {
    const R: f32 = 0.2;
    let x = x.clamp(0.0, 1.0);
    let v = 1.0 / (1.0 - R);
    if x < R {
        v * x * x / (2.0 * R)
    } else if x > 1.0 - R {
        1.0 - v * (1.0 - x) * (1.0 - x) / (2.0 * R)
    } else {
        v * (x - R * 0.5)
    }
}

/// Касательные ключа `i` (вход, выход) канала `k`: Бессель, ограниченный, ноль на экстремумах.
fn tangents(keys: &[Key], i: usize, k: usize) -> (f32, f32) {
    let slope = |a: usize| (keys[a + 1].c[k] - keys[a].c[k]) / (keys[a + 1].t - keys[a].t).max(1e-4);
    if i == 0 || i + 1 == keys.len() {
        return (0.0, 0.0);
    }
    let (d0, d1) = (slope(i - 1), slope(i));
    if keys[i].stop {
        return (d0 * 1.5, 0.0);
    }
    if d0 * d1 <= 0.0 {
        return (0.0, 0.0);
    }
    let (h0, h1) = (keys[i].t - keys[i - 1].t, keys[i + 1].t - keys[i].t);
    let lim = 2.0 * d0.abs().min(d1.abs());
    let m = ((d0 * h1 + d1 * h0) / (h0 + h1)).clamp(-lim, lim);
    (m, m)
}

fn sample(keys: &[Key], t: f32, k: usize) -> f32 {
    let last = keys.len() - 1;
    if t <= keys[0].t {
        return keys[0].c[k];
    }
    if t >= keys[last].t {
        return keys[last].c[k];
    }
    let i = keys.partition_point(|q| q.t <= t) - 1;
    let (a, b) = (&keys[i], &keys[i + 1]);
    let h = (b.t - a.t).max(1e-4);
    let u = (t - a.t) / h;
    let (m0, m1) = (tangents(keys, i, k).1 * h, tangents(keys, i + 1, k).0 * h);
    let (u2, u3) = (u * u, u * u * u);
    a.c[k] * (2.0 * u3 - 3.0 * u2 + 1.0) + m0 * (u3 - 2.0 * u2 + u) + b.c[k] * (3.0 * u2 - 2.0 * u3) + m1 * (u3 - u2)
}

/// Градусы (pitch, yaw, roll) таблицы → поворот.
fn rot(c: &[f32]) -> Quat {
    Quat::from_euler(EulerRot::YXZ, c[1].to_radians(), -c[0].to_radians(), c[2].to_radians())
}

/// Начало и конец пути: место прежней позы, углы рта. Сам поворот от прежней позы идёт
/// кватернионом (`update`): у углов Эйлера рыба вперёд носом попадает в складку 90°.
fn rest_channels(pos: Vec3, c: &FoodClip) -> P {
    let mut p = c.mouth;
    (p[0], p[1], p[2]) = (pos.x, pos.y, pos.z);
    (p[6], p[7], p[8]) = (0.0, 0.0, 0.0);
    p
}

#[derive(Clone, Copy)]
struct Chew {
    from: f32,
    len: f32,
    cycles: f32,
}

/// Доля пути от покоя ко рту, с которой стоит средний ключ подъёма.
const MID: f32 = 0.55;

#[derive(Clone)]
pub struct EatingAnimator {
    kind: FoodAnimKind,
    rng: u32,
    active: bool,
    t: f32,
    total: f32,
    keys: Vec<Key>,
    phases: Vec<(f32, Phase)>,
    events: Vec<(f32, EatEvent)>,
    next_event: usize,
    chews: Vec<Chew>,
    swallow_at: f32,
    done: bool,
    stage: usize,
    first_side: usize,
    existing: (Vec3, Quat),
    /// Отмена: сколько прошло, длительность, вес в её начале.
    cancel: Option<(f32, f32, f32)>,
    weight: f32,
    emit_cancelled: bool,
    /// Маятник полосы: угол и скорость (рад) по крену и тангажу.
    swing: [Vec2; 2],
    flick_at: Option<f32>,
}

impl Default for EatingAnimator {
    fn default() -> Self {
        Self {
            kind: FoodAnimKind::Generic,
            rng: 0x9E37_79B9,
            active: false,
            t: 0.0,
            total: 0.0,
            keys: Vec::new(),
            phases: Vec::new(),
            events: Vec::new(),
            next_event: 0,
            chews: Vec::new(),
            swallow_at: 0.0,
            done: false,
            stage: 0,
            first_side: 0,
            existing: (Vec3::new(data::REST[0], data::REST[1], data::REST[2]), rot(&data::REST[3..6])),
            cancel: None,
            weight: 0.0,
            emit_cancelled: false,
            swing: [Vec2::ZERO; 2],
            flick_at: None,
        }
    }
}

impl EatingAnimator {
    fn rand(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    fn vary(&mut self, k: f32) -> f32 {
        1.0 + (self.rand() * 2.0 - 1.0) * k
    }

    /// Поза без еды (точка хвата, поворот в рамке предмета): с неё начинается подъём, в неё же опускание.
    pub fn set_existing(&mut self, pos: Vec3, q: Quat) {
        // До первого шага путь ещё можно подвинуть ровно под прежнюю позу.
        if self.active && self.t == 0.0 && self.cancel.is_none() {
            let c = rest_channels(pos, self.kind.clip());
            let d: P = std::array::from_fn(|i| c[i] - self.keys[0].c[i]);
            let n = self.keys.len() - 1;
            for (i, k) in [(0, 1.0), (1, 1.0), (2, 1.0 - MID), (n, 1.0)] {
                self.keys[i].c = add(self.keys[i].c, d, k);
            }
        }
        self.existing = (pos, q);
    }

    /// Начать. false — уже едим. Правила игры (голод, бег) проверяет `input`.
    pub fn start(&mut self, kind: FoodAnimKind, eat_time: Option<f32>) -> bool {
        if self.active {
            return false;
        }
        let c = kind.clip();
        let eat_time = eat_time.unwrap_or(c.eat_time);
        let rest = rest_channels(self.existing.0, c);
        let side = usize::from(self.rand() < 0.5);
        let key = |t: f32, c: P| Key { t, c, stop: false };
        let mut keys = vec![key(0.0, rest)];
        let mut phases = vec![(0.0, Phase::Raise)];
        let mut events = Vec::new();
        let mut chews: Vec<Chew> = Vec::new();
        let raise = c.raise * self.vary(data::SPEED_VAR);
        let mid: P = std::array::from_fn(|i| rest[i] * (1.0 - MID) + c.mouth[i] * MID);
        keys.push(key(raise * 0.15, add(rest, c.raise_dip, 1.0)));
        keys.push(key(raise * 0.55, add(mid, c.raise_mid, self.vary(data::POSE_VAR))));
        keys.push(key(raise * 0.87, add(c.mouth, c.overshoot, 1.0)));
        keys.push(key(raise, c.mouth));
        let mut t = raise;
        let mut base = c.mouth;
        for i in 0..c.bites {
            let s = if (i + side).is_multiple_of(2) { 1.0 } else { -1.0 };
            let at = add(base, c.side, s * self.vary(data::POSE_VAR));
            phases.push((t, Phase::Anticipate(i)));
            t += c.anticipate_secs * self.vary(data::SPEED_VAR);
            keys.push(key(t, add(at, c.anticipate, self.vary(data::POSE_VAR))));
            phases.push((t, Phase::Bite(i)));
            t += c.bite_secs * self.vary(data::SPEED_VAR);
            let mut hit = add(at, c.bite, self.vary(data::POSE_VAR));
            hit[2] = hit[2].min(data::NEAREST_Z - 0.005);
            keys.push(Key { t, c: hit, stop: true });
            events.push((t, EatEvent::Bite(i)));
            phases.push((t, Phase::Chew(i)));
            let (lo, hi) = c.chew_cycles;
            let cycles = (lo + (self.rand() * (hi - lo + 1) as f32) as u32).min(hi);
            let len = cycles as f32 / c.chew_hz * self.vary(data::SPEED_VAR);
            base = add(base, c.per_bite, 1.0);
            base[2] = base[2].min(data::NEAREST_Z - 0.03);
            keys.push(key(t + len * 0.30, add(add(base, c.side, s * 0.5), c.tear, self.vary(data::POSE_VAR))));
            chews.push(Chew { from: t, len, cycles: cycles as f32 });
            events.extend((0..cycles).map(|k| (t + len * (k as f32 + 0.5) / cycles as f32, EatEvent::ChewTick)));
            t += len;
            keys.push(key(t, base));
        }
        phases.push((t, Phase::Swallow));
        events.push((t, EatEvent::Swallow));
        let swallow_at = t;
        let len = c.swallow_secs * self.vary(data::SPEED_VAR);
        keys.push(key(t + len * 0.5, add(base, c.swallow, 1.0)));
        t += len;
        keys.push(key(t, base));
        events.push((t, EatEvent::Done));
        phases.push((t, Phase::Lower));
        let mut flick_at = None;
        if let Some(f) = c.flick {
            t += f.windup_secs;
            keys.push(key(t, add(base, f.windup, 1.0)));
            flick_at = Some(t);
            keys.push(key(t + f.secs * 0.45, add(base, data::FLICK_HAND[0], 1.0)));
            t += f.secs;
            keys.push(key(t, add(base, data::FLICK_HAND[1], 1.0)));
        }
        let lower = c.lower * self.vary(data::SPEED_VAR);
        keys.push(key(t + lower * 0.15, add(keys[keys.len() - 1].c, c.lower_dip, 1.0)));
        t += lower;
        keys.push(key(t, rest));

        let k = eat_time / t;
        keys.iter_mut().for_each(|q| q.t *= k);
        phases.iter_mut().for_each(|q| q.0 *= k);
        events.iter_mut().for_each(|q| q.0 *= k);
        for q in &mut chews {
            q.from *= k;
            q.len *= k;
        }
        *self = Self {
            kind,
            rng: self.rng,
            active: true,
            total: eat_time,
            keys,
            phases,
            events,
            chews,
            swallow_at: swallow_at * k,
            first_side: side,
            existing: self.existing,
            flick_at: flick_at.map(|f| f * k),
            ..Self::default()
        };
        true
    }

    /// Мягко прервать: ничего не съедено. После `Done` отменять нечего, рука просто уходит.
    pub fn cancel(&mut self, blend: f32) {
        if self.active && self.cancel.is_none() {
            self.cancel = Some((0.0, blend.max(1e-3), self.weight));
            self.emit_cancelled = !self.done;
        }
    }

    /// Оборвать сразу, без событий.
    pub fn reset(&mut self) {
        self.active = false;
        self.weight = 0.0;
        self.cancel = None;
        self.emit_cancelled = false;
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn cancelling(&self) -> bool {
        self.cancel.is_some()
    }

    pub fn elapsed(&self) -> f32 {
        self.t
    }

    pub fn kind(&self) -> FoodAnimKind {
        self.kind
    }

    pub fn phase(&self) -> Phase {
        let i = self.phases.partition_point(|p| p.0 <= self.t);
        self.phases.get(i.saturating_sub(1)).map_or(Phase::Raise, |p| p.1)
    }

    pub fn update(&mut self, dt: f32) -> EatOutput {
        let mut out = EatOutput::default();
        if !self.active {
            return out;
        }
        let c = self.kind.clip();
        let before = self.phase();
        // Отмена: движение замирает, иначе оно складывается с уходом руки в рывок.
        self.t += dt * self.cancel.map_or(1.0, |(el, len, _)| (1.0 - 3.0 * el / len).max(0.0));
        if self.emit_cancelled {
            self.emit_cancelled = false;
            out.events.push(EatEvent::Cancelled);
        }
        if self.cancel.is_none() {
            while let Some(&(_, ev)) = self.events.get(self.next_event).filter(|e| e.0 <= self.t) {
                self.next_event += 1;
                match ev {
                    EatEvent::Bite(i) => self.stage = i + 1,
                    EatEvent::Done => self.done = true,
                    _ => {}
                }
                out.events.push(ev);
            }
        }
        self.weight = match self.cancel.as_mut() {
            Some((el, len, from)) => {
                *el += dt;
                *from * (1.0 - glide(*el / *len))
            }
            None => smooth(self.t / data::BLEND_IN).min(glide((self.total - self.t) / data::BLEND_OUT)),
        };
        out.weight = self.weight;
        out.bite_stage = self.stage as f32;
        if self.t >= self.total || self.cancel.is_some_and(|(el, len, _)| el >= len) {
            self.reset();
            return out;
        }

        let t = self.t;
        let mut p: P = std::array::from_fn(|k| sample(&self.keys, if k < 3 { t } else { t - data::ROT_LAG }, k));
        let mut cam = Vec2::ZERO;
        let bump = |u: f32| if (0.0..1.0).contains(&u) { (std::f32::consts::PI * u).sin().powi(2) } else { 0.0 };
        for ch in &self.chews {
            let u = (t - ch.from) / ch.len;
            if (0.0..1.0).contains(&u) {
                let w = 0.5 - 0.5 * (std::f32::consts::TAU * ch.cycles * u).cos();
                p[1] -= c.chew.y * w;
                p[3] += c.chew.pitch * w;
                cam.x += c.camera.chew_y * (w * 2.0 - 1.0) * smooth(u * 8.0).min(smooth((1.0 - u) * 8.0));
                cam.y += c.camera.sip_tilt.to_radians() * bump(u);
            }
        }
        cam.x -= c.camera.swallow_dip * bump((t - self.swallow_at) / c.camera.swallow_secs);
        p[2] = p[2].min(data::NEAREST_Z);
        // Полоса качается: толчок на каждом движении руки.
        if let Some(w) = c.wobble {
            let om = w.hz * std::f32::consts::TAU;
            if self.phase() != before {
                let sign = if self.rand() < 0.5 { -1.0 } else { 1.0 };
                let v = w.degrees.to_radians() * om;
                self.swing[0].y += sign * v;
                self.swing[1].y += v * 0.6;
            }
            let n = (dt / 0.004).ceil().max(1.0);
            for s in &mut self.swing {
                for _ in 0..n as usize {
                    s.y += (-om * om * s.x - 2.0 * w.damping * om * s.y) * dt / n;
                    s.x += s.y * dt / n;
                }
            }
        }
        let item_pos = Vec3::new(p[0], p[1], p[2]);
        let turned = Quat::from_euler(EulerRot::ZXY, self.swing[0].x, self.swing[1].x, 0.0) * rot(&p[3..6]);
        // Из прежнего поворота за подъём, обратно в него за опускание.
        let (up, down) = (self.phases[1].0, self.keys[self.keys.len() - 2].t);
        let turn = smooth(t / up).min(smooth((self.total - t) / (self.total - down)));
        let item_rot = self.existing.1.slerp(turned, turn);
        let mut pose = EatPose { item_pos, item_rot, hand_pos: item_pos, hand_rot: rot(&p[6..9]) };
        if let (Some(at), Some(f)) = (self.flick_at, c.flick)
            && t > at
        {
            let u = (t - at) / f.secs;
            let k = u.min(1.0).powf(1.3);
            pose.item_pos += Vec3::from_array(f.throw) * k;
            pose.item_rot = Quat::from_rotation_x((f.spin * k).to_radians()) * pose.item_rot;
            out.flicked = u >= 1.0;
        }
        out.camera = if data::EAT_CAMERA_FEEDBACK { cam * self.weight } else { Vec2::ZERO };
        out.pose = Some(pose);
        out
    }
}

// ---------- смешивание с рукой (вызывает hands::animate) ----------

/// Как модель еды сидит в рамке предмета.
pub struct Grip {
    pub rot: Quat,
    pub pivot: Vec3,
    pub scale: f32,
}

impl Grip {
    pub fn of(kind: FoodAnimKind) -> Grip {
        let c = kind.clip();
        let e = c.model_euler.map(f32::to_radians);
        Grip { rot: Quat::from_euler(EulerRot::YXZ, e[1], e[0], e[2]), pivot: Vec3::from_array(c.pivot), scale: c.scale }
    }

    /// Прежняя поза модели (оси камеры) → точка хвата и поворот рамки.
    pub fn frame(&self, model: &Transform) -> (Vec3, Quat) {
        (model.transform_point(self.pivot), model.rotation * self.rot.inverse())
    }

    /// existing.lerp(поза еды, weight) — в точке хвата, чтобы предмет не «плавал» вокруг неё.
    pub fn mix(&self, existing: &Transform, pose: &EatPose, w: f32) -> Transform {
        let (p0, q0) = self.frame(existing);
        let rotation = q0.slerp(pose.item_rot, w) * self.rot;
        let scale = existing.scale.lerp(Vec3::splat(self.scale), w);
        Transform { translation: p0.lerp(pose.item_pos, w) - rotation * (scale * self.pivot), rotation, scale }
    }
}

/// Состояние еды в игре.
#[derive(Resource, Default)]
pub struct Eating {
    pub anim: EatingAnimator,
    /// Что едим (или ели последним: по нему возвращается целая модель).
    item: Option<Item>,
    /// Итог кадра (пишет `hands::animate`, читает `effects`).
    pub out: EatOutput,
    /// Рука показана и свободна (пишет `hands::animate`).
    pub hand_ready: bool,
    /// Съели: рука уходит вниз за следующей штукой.
    pub refill: bool,
    /// Показывать стадию укусов.
    visual: bool,
    /// Отладка: предмет «в руке» без траты.
    pub test: Option<Item>,
    /// Снимок: замереть на этой секунде.
    freeze: Option<f32>,
    /// Снимок: съесть предмет из руки по-настоящему.
    force: bool,
}

impl Eating {
    pub fn active(&self) -> bool {
        self.anim.is_active()
    }

    /// Съедено, рука ещё доигрывает опускание.
    pub fn finishing(&self) -> bool {
        self.anim.is_active() && self.anim.done
    }

    /// Оборвать: смерть, рука спрятана, сменился показанный предмет.
    pub fn reset(&mut self) {
        self.anim.reset();
        self.refill = false;
        self.visual = false;
        self.test = None;
        self.out = EatOutput::default();
    }

    /// Шаг анимации: позу предмета и руки (в осях камеры) смешать с прежней.
    pub fn apply(&mut self, dt: f32, item: &mut Transform, arm: &mut Transform, rest_arm: Transform, fist0: Vec3) {
        let grip = Grip::of(self.anim.kind());
        let (p, q) = grip.frame(item);
        self.anim.set_existing(p, q);
        let dt = self.freeze.map_or(dt, |f| dt.min((f - self.anim.elapsed()).max(0.0)));
        self.out = self.anim.update(dt);
        let Some(pose) = self.out.pose else {
            return;
        };
        let w = self.out.weight;
        *item = grip.mix(item, &pose, w);
        let goal = Transform::from_translation(pose.hand_pos) * Transform::from_rotation(pose.hand_rot) * Transform::from_translation(-fist0) * rest_arm;
        arm.translation = arm.translation.lerp(goal.translation, w);
        arm.rotation = arm.rotation.slerp(goal.rotation, w);
    }
}

// ---------- модель с укусами ----------

/// Клетки модели еды после `stage` укусов; `None` — съедено целиком.
fn bitten(item: Item, kind: FoodAnimKind, side: usize, stage: usize) -> Option<Vox> {
    let c = kind.clip();
    let full = crate::hands::models::item_vox(item, crate::inventory::Mods::legacy(item).parts);
    let (lo, hi) = full.bounds();
    let mid = (lo + hi).as_vec3() * 0.5;
    let half = ((hi - lo).as_vec3() * 0.5).max(Vec3::splat(0.5));
    let size = half.max_element();
    let cuts = &c.cuts[..stage.min(c.cuts.len())];
    let mirror = if side == 0 { 1.0 } else { -1.0 };
    let cut = |p: IVec3| {
        cuts.iter().any(|q| match q {
            Cut::All => true,
            Cut::Above(k) => (p.y as f32 - mid.y) / half.y < *k,
            Cut::Sphere { c, r } => p.as_vec3().distance(mid + Vec3::new(c[0] * mirror, c[1], c[2]) * half) < r * size,
        })
    };
    let mut m = full.retain(|p| !cut(p));
    // Срез — цвет мякоти.
    if let Some(inner) = c.inner {
        let dirs = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z];
        m.recolor(|p, col| if dirs.iter().any(|d| full.has(p + *d) && cut(p + *d)) { inner } else { col });
    }
    if c.skeleton && stage > 0 {
        skeleton(&mut m, &full, lo, hi);
    }
    // Отрезанные от руки куски в воздухе не висят.
    let hold = Vec3::from_array(c.pivot) / crate::hands::models::VS;
    let m = m.connected(hold);
    (!m.is_empty()).then_some(m)
}

/// Кости вдоль Z внутри рыбы: хребет, рёбра, голова с глазом, хвост (и палочка, если была).
fn skeleton(m: &mut Vox, full: &Vox, lo: IVec3, hi: IVec3) {
    let y = hi.y - 2;
    // Кости — только внутри тела: до укуса их не видно.
    let mut bone = |x: i32, y: i32, z: i32, c: Rgb| {
        let p = IVec3::new(x, y, z);
        if full.has(p) && !m.has(p) {
            m.set(p, c);
        }
    };
    for z in lo.z..=hi.z {
        bone(0, y, z, data::BONE);
        bone(-1, y, z, data::BONE);
        let from_head = z - lo.z;
        if (4..=10).contains(&from_head) && from_head % 2 == 0 {
            for k in 1..=2 {
                for (x, dy) in [(0, k), (0, -k), (k, 0), (-1 - k, 0)] {
                    bone(x, y + dy, z, data::BONE_DARK);
                }
            }
        }
        // Голова и хвост: сплошные пластины.
        if from_head <= 2 || z >= hi.z - 1 {
            for dy in -2..=2 {
                let c = if from_head == 1 && dy == 1 { data::BONE_EYE } else { data::BONE };
                bone(0, y + dy, z, c);
                bone(-1, y + dy, z, c);
            }
        }
    }
    for yy in lo.y..y {
        bone(0, yy, -1, data::STICK);
    }
}

/// Вид еды, предмет, сторона первого укуса, стадия.
type StageKey = (FoodAnimKind, Item, usize, usize);

#[derive(Resource, Default)]
struct StageMeshes(HashMap<StageKey, Option<Handle<Mesh>>>);

/// Ставит модели в руке меш нужной стадии (после `animate`).
fn present(
    mut eat: ResMut<Eating>,
    mut cache: ResMut<StageMeshes>,
    mut meshes: ResMut<Assets<Mesh>>,
    hands: Res<crate::hands::HandAssets>,
    mut held: Query<(&mut Mesh3d, &mut Visibility), With<crate::hands::HeldModel>>,
) {
    let (Some(item), Ok((mut mesh, mut vis))) = (eat.item, held.single_mut()) else {
        return;
    };
    // Доиграли отмену — модель снова целая.
    if eat.visual && !eat.anim.is_active() && !eat.refill {
        eat.visual = false;
        eat.test = None;
    }
    let full = hands.mesh(item);
    let mine = mesh.0 == full || cache.0.iter().any(|(k, h)| k.1 == item && h.as_ref() == Some(&mesh.0));
    if !eat.visual || !mine {
        if mine && mesh.0 != full {
            mesh.0 = full;
        }
        vis.set_if_neq(Visibility::Inherited);
        eat.visual = false;
        eat.item = None;
        return;
    }
    let kind = eat.anim.kind();
    let (stage, side) = (eat.anim.stage, eat.anim.first_side);
    let want = if stage == 0 {
        Some(full)
    } else {
        // Все стадии сразу, дальше — из кэша.
        for s in 1..=kind.clip().bites {
            cache.0.entry((kind, item, side, s)).or_insert_with(|| bitten(item, kind, side, s).map(|v| meshes.add(crate::hands::models::mesh_of(&v))));
        }
        cache.0.get(&(kind, item, side, stage)).cloned().flatten()
    };
    let gone = want.is_none() || eat.out.flicked || (eat.refill && !eat.anim.is_active());
    if let Some(w) = want
        && mesh.0 != w
    {
        mesh.0 = w;
    }
    vis.set_if_neq(if gone { Visibility::Hidden } else { Visibility::Inherited });
}

// ---------- ввод, отмена, эффект ----------

/// Событие еды (крючок для звуков и всего, что захочет на него смотреть).
#[allow(dead_code)]
#[derive(Message, Clone, Copy, Debug)]
pub struct EatEventMsg {
    pub item: Item,
    pub kind: FoodAnimKind,
    pub event: EatEvent,
}

/// Крючок звука (звуков эффектов в игре пока нет): id — из таблицы.
#[allow(dead_code)]
#[derive(Message, Clone, Copy, Debug)]
pub struct EatSound(pub &'static str);

/// Всё, что не даёт есть.
#[derive(bevy::ecs::system::SystemParam)]
struct Blockers<'w, 's> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    carry: Res<'w, crate::item_physics::Carry>,
    charge: Res<'w, crate::drops::Charge>,
    lock: Res<'w, crate::hands::HandLock>,
    ui: Res<'w, crate::inventory::InventoryUi>,
    chat: Res<'w, crate::chat::ChatState>,
    map: Res<'w, crate::map::MapUi>,
    screen: Res<'w, crate::menu::Screen>,
    death: Res<'w, crate::death_system::DeathState>,
    cursor: Query<'w, 's, &'static bevy::window::CursorOptions, With<bevy::window::PrimaryWindow>>,
}

impl Blockers<'_, '_> {
    fn any(&self) -> bool {
        let sprint = self.keys.pressed(KeyCode::ShiftLeft) && self.keys.pressed(KeyCode::KeyW);
        let free_mouse = !crate::shot::active() && self.cursor.single().is_ok_and(|c| c.grab_mode == bevy::window::CursorGrabMode::None);
        sprint
            || free_mouse
            || self.carry.0.is_some()
            || self.charge.0 > 0.0
            || self.lock.0
            || self.ui.open
            || self.ui.typing
            || (self.chat.open && !crate::shot::active())
            || self.map.busy()
            || *self.screen != crate::menu::Screen::Playing
            || self.death.input_blocked()
    }
}

#[allow(clippy::too_many_arguments)]
fn input(
    mouse: Res<ButtonInput<MouseButton>>,
    inv: Res<crate::inventory::Inventory>,
    vitals: Res<crate::hud::Vitals>,
    block: Blockers,
    mut damage: MessageReader<crate::survival::Damage>,
    mut eat: ResMut<Eating>,
    mut tool: ResMut<super::bridge::Animator>,
    mut notice: ResMut<crate::inventory::Notice>,
) {
    // Голодный урон не мешает есть: иначе умирающий от голода не поест.
    let hurt = damage.read().any(|d| d.cause != crate::survival::DamageCause::Starvation);
    let held = eat.test.or(inv.held());
    if eat.active() {
        // Съеденная последняя штука — не смена предмета.
        let swapped = held != eat.item && (!eat.anim.done || held.is_some());
        if hurt || swapped || block.any() {
            eat.anim.cancel(data::CANCEL_BLEND);
        }
        return;
    }
    let click = mouse.just_pressed(MouseButton::Right) || eat.test.is_some() || std::mem::take(&mut eat.force);
    let Some((item, food)) = held.and_then(|i| i.food().map(|f| (i, f))).filter(|_| click) else {
        return;
    };
    if block.any() || hurt || eat.refill || !eat.hand_ready {
        return;
    }
    // Еда не нужна сытому, питьё — напившемуся.
    let drink = item == Item::WaterBottle;
    let full = if drink { vitals.thirst >= vitals.max_thirst - 0.5 } else { vitals.hunger >= vitals.max_hunger - 0.5 };
    if eat.test.is_none() && full {
        notice.0 = Some(if drink { "Пить не хочется" } else { "Ты не голоден" }.into());
        return;
    }
    // В отладке вид задан клавишей.
    let kind = if eat.test.is_some() { eat.anim.kind() } else { food.anim };
    if eat.anim.start(kind, food.secs) {
        eat.item = Some(item);
        eat.visual = true;
        tool.0.cancel(0.15);
    }
}

fn effects(
    mut eat: ResMut<Eating>,
    mut inv: ResMut<crate::inventory::Inventory>,
    mut v: ResMut<crate::hud::Vitals>,
    mut msgs: MessageWriter<EatEventMsg>,
    mut sounds: MessageWriter<EatSound>,
    mut cam: ResMut<crate::death_system::ExtraCameraOffset>,
    (mut bottles, eye): (MessageWriter<crate::inventory::Gain>, Query<&GlobalTransform, With<crate::player::PlayerCamera>>),
) {
    cam.set_if_neq(crate::death_system::ExtraCameraOffset { y: eat.out.camera.x, pitch: eat.out.camera.y });
    let Some(item) = eat.item else {
        return;
    };
    let kind = eat.anim.kind();
    let s = kind.clip().sounds;
    for i in 0..eat.out.events.len() {
        let event = eat.out.events[i];
        msgs.write(EatEventMsg { item, kind, event });
        let sound = match event {
            EatEvent::Bite(_) => s[0],
            EatEvent::ChewTick => s[1],
            EatEvent::Swallow => s[2],
            EatEvent::Done => s[3],
            EatEvent::Cancelled => continue,
        };
        sounds.write(EatSound(sound));
        if event != EatEvent::Done {
            continue;
        }
        eat.refill = true;
        if eat.test.is_none()
            && inv.held() == Some(item)
            && let Some(food) = item.food()
        {
            v.hunger = (v.hunger + food.hunger).min(v.max_hunger);
            v.thirst = (v.thirst + item.drink()).min(v.max_thirst);
            if matches!(item, Item::WaterBottle | Item::HoneyBottle) {
                bottles.write(crate::inventory::Gain { item: Item::Bottle, count: 1, at: eye.single().map_or(Vec3::ZERO, |t| t.translation()), wear: 0, mods: None });
            }
            let k = inv.selected;
            inv.use_one(k);
        }
    }
}

// ---------- частицы ----------

const POOL: usize = 48;

#[derive(Component, Default)]
struct Bit {
    vel: Vec3,
    life: f32,
    max: f32,
    gravity: f32,
    size: f32,
    shrink: bool,
}

#[derive(Resource)]
struct BitAssets {
    mesh: Handle<Mesh>,
    crumbs: Vec<Vec<Handle<StandardMaterial>>>,
    steam: Vec<Handle<StandardMaterial>>,
    drops: Vec<Handle<StandardMaterial>>,
}

fn setup_bits(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let mut mat = |c: &Rgb| mats.add(StandardMaterial { base_color: Color::srgb(c[0], c[1], c[2]), perceptual_roughness: 0.8, reflectance: 0.2, ..default() });
    commands.insert_resource(BitAssets {
        mesh: meshes.add(Cuboid::from_length(1.0)),
        crumbs: data::CLIPS.iter().map(|c| c.crumbs.iter().map(&mut mat).collect()).collect(),
        steam: data::STEAM_COLORS.iter().map(&mut mat).collect(),
        drops: data::DROP_COLORS.iter().map(&mut mat).collect(),
    });
}

fn spawn_bits(mut commands: Commands, assets: Res<BitAssets>, lib: Res<super::AnimLibrary>, cams: Query<Entity, Added<crate::player::PlayerCamera>>) {
    use bevy::camera::visibility::RenderLayers;
    let layer = RenderLayers::layer(if lib.common.own_camera { super::VIEWMODEL_LAYER } else { crate::water::WATER_LAYER });
    for cam in &cams {
        commands.entity(cam).with_children(|c| {
            for _ in 0..POOL {
                c.spawn((
                    Bit::default(),
                    Mesh3d(assets.mesh.clone()),
                    MeshMaterial3d(assets.steam[0].clone()),
                    Transform::from_scale(Vec3::splat(0.001)),
                    Visibility::Hidden,
                    bevy::light::NotShadowCaster,
                    layer.clone(),
                ));
            }
        });
    }
}

fn particles(
    time: Res<Time>,
    eat: Res<Eating>,
    assets: Res<BitAssets>,
    mut bits: Query<(&mut Bit, &mut Transform, &mut Visibility, &mut MeshMaterial3d<StandardMaterial>)>,
    mut seed: Local<u32>,
    mut last_t: Local<f32>,
) {
    // Снимок замер — частицы тоже.
    let frozen = eat.active() && eat.freeze.is_some_and(|f| eat.anim.elapsed() >= f);
    let dt = if frozen { 0.0 } else { time.delta_secs().min(0.05) };
    let mut rnd = || {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 8) as f32 / (1u32 << 24) as f32
    };
    let clear = eat.anim.cancelling();
    for (mut b, mut tf, mut vis, _) in &mut bits {
        if b.life <= 0.0 {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        if clear {
            b.life = b.life.min(0.15);
        }
        b.life -= dt;
        b.vel.y -= b.gravity * dt;
        tf.translation += b.vel * dt;
        let k = if b.shrink { (b.life / b.max).clamp(0.0, 1.0) } else { 1.0 };
        tf.scale = Vec3::splat((b.size * k).max(1e-4));
    }
    let kind = eat.anim.kind();
    let clip = kind.clip();
    let now = eat.anim.elapsed();
    let t0 = std::mem::replace(&mut *last_t, if eat.active() { now } else { 0.0 });
    let Some(pose) = eat.out.pose.filter(|_| !clear) else {
        return;
    };
    let mut free = bits.iter_mut().filter(|b| b.0.life <= 0.0);
    let mut emit = |pos: Vec3, bit: Bit, m: &Handle<StandardMaterial>| {
        if let Some((mut b, mut tf, mut vis, mut mat)) = free.next() {
            tf.translation = pos;
            tf.scale = Vec3::splat(bit.size);
            *b = bit;
            mat.0 = m.clone();
            *vis = Visibility::Inherited;
        }
    };
    // Пиксель экрана на этой глубине — около 1,2–1,5 мм: кубики 2–4 пикселя.
    let crumbs = &assets.crumbs[kind.index()];
    if !crumbs.is_empty() && eat.out.events.iter().any(|e| matches!(e, EatEvent::Bite(_))) {
        let (lo, hi) = clip.crumb_count;
        for _ in 0..(lo + (rnd() * (hi - lo + 1) as f32) as u32).min(hi) {
            let pos = Vec3::new(0.01 + (rnd() - 0.5) * 0.09, -0.085 + rnd() * 0.03, -0.27);
            let vel = Vec3::new((rnd() - 0.5) * 0.5, 0.10 + rnd() * 0.25, -rnd() * 0.12);
            let size = 0.0026 + rnd() * 0.0022;
            let m = &crumbs[(rnd() * crumbs.len() as f32) as usize % crumbs.len()];
            emit(pos, Bit { vel, life: 0.5, max: 0.5, gravity: 1.6, size, shrink: false }, m);
        }
    }
    let crossed = |at: &&f32| **at > t0 && **at <= now;
    let up = pose.item_rot * Vec3::Y;
    for _ in clip.steam.iter().filter(crossed) {
        let pos = pose.item_pos + up * (0.04 + rnd() * 0.12) + Vec3::Z * 0.03;
        for (k, m) in assets.steam.iter().enumerate() {
            let pos = pos + Vec3::new(k as f32 * 0.004, k as f32 * 0.006, 0.0);
            let vel = Vec3::new((rnd() - 0.5) * 0.02, 0.06, 0.0);
            emit(pos, Bit { vel, life: 1.0, max: 1.0, gravity: 0.0, size: 0.0055, shrink: true }, m);
        }
    }
    for _ in clip.drops.iter().filter(crossed) {
        let pos = pose.item_pos - up * (0.10 + rnd() * 0.10) + Vec3::new((rnd() - 0.5) * 0.04, 0.0, 0.01);
        let m = &assets.drops[(rnd() * 2.0) as usize % 2];
        emit(pos, Bit { vel: Vec3::new(0.0, -0.05, 0.0), life: 0.6, max: 0.6, gravity: 1.2, size: 0.004, shrink: false }, m);
    }
}

// ---------- плагин ----------

pub struct EatingPlugin;

impl Plugin for EatingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Eating>()
            .init_resource::<StageMeshes>()
            .add_message::<EatEventMsg>()
            .add_message::<EatSound>()
            .add_systems(Startup, setup_bits)
            .add_systems(
                Update,
                (
                    input.before(crate::hands::HandAnimate),
                    (effects, present, spawn_bits, particles).chain().after(crate::hands::HandAnimate).before(crate::death_system::CameraOffsets),
                ),
            );
        #[cfg(debug_assertions)]
        app.add_systems(Update, debug_keys.before(input));
    }
}

/// Отладка: Numpad 6 — следующий вид еды; DREAMORE_EAT — один раз для снимка.
#[cfg(debug_assertions)]
fn debug_keys(
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<crate::menu::Screen>,
    mut eat: ResMut<Eating>,
    mut n: Local<usize>,
    mut shot: Local<bool>,
    mut last: Local<Option<Phase>>,
    inv: Res<crate::inventory::Inventory>,
) {
    if std::env::var("DREAMORE_EAT").is_ok_and(|v| v.starts_with("real")) && eat.hand_ready && !eat.active() && inv.held().is_some_and(|i| i.food().is_some()) {
        eat.force = true;
    }
    if *screen != crate::menu::Screen::Playing {
        return;
    }
    let mut go = None;
    if keys.just_pressed(KeyCode::Numpad6) && !eat.active() && !eat.refill {
        go = Some(FoodAnimKind::ALL[*n % FoodAnimKind::ALL.len()]);
        *n += 1;
    }
    if !std::mem::replace(&mut *shot, true)
        && let Ok(v) = std::env::var("DREAMORE_EAT")
    {
        let (name, at) = v.split_once(' ').unwrap_or((&v, "1"));
        go = FoodAnimKind::ALL.into_iter().find(|k| format!("{k:?}").eq_ignore_ascii_case(name));
        eat.freeze = at.parse().ok();
    }
    if let Some(kind) = go {
        info!("еда: {kind:?}");
        eat.anim.kind = kind;
        eat.test = Some(match kind {
            FoodAnimKind::Fish => Item::CookedFish,
            FoodAnimKind::Kelp => Item::Kelp,
            _ => Item::Bread,
        });
    }
    let phase = (eat.test.is_some() && eat.active()).then(|| eat.anim.phase());
    if phase != *last {
        if let Some(p) = phase {
            info!("еда: фаза {p:?} t={:.2}", eat.anim.elapsed());
        }
        *last = phase;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 144.0;

    fn begin(kind: FoodAnimKind, seed: u32) -> EatingAnimator {
        let mut a = EatingAnimator { rng: seed, ..default() };
        assert!(a.start(kind, None));
        assert!(!a.start(kind, None));
        a
    }

    fn run(kind: FoodAnimKind, seed: u32) -> (Vec<EatEvent>, f32) {
        let mut a = begin(kind, seed);
        let (mut ev, mut t) = (vec![], 0.0);
        while a.is_active() {
            ev.extend(a.update(DT).events);
            t += DT;
        }
        (ev, t)
    }

    #[test]
    fn lasts_exactly_eat_time_and_phases_fill_it() {
        for kind in FoodAnimKind::ALL {
            for seed in 1..30 {
                for secs in [None, Some(5.0)] {
                    let mut a = EatingAnimator { rng: seed, ..default() };
                    a.start(kind, secs);
                    let want = secs.unwrap_or(kind.clip().eat_time);
                    assert!((a.keys.last().unwrap().t - want).abs() < 1e-3, "{kind:?}");
                    assert!(a.phases.windows(2).all(|w| w[1].0 > w[0].0));
                    let ends = a.phases.iter().skip(1).map(|p| p.0).chain([a.total]);
                    let sum: f32 = a.phases.iter().zip(ends).map(|(p, e)| e - p.0).sum();
                    assert!((sum - want).abs() < 1e-3);
                }
                let t = run(kind, seed).1;
                assert!((t - kind.clip().eat_time).abs() < 3.0 * DT, "{kind:?} {t}");
            }
        }
    }

    #[test]
    fn events_in_order() {
        for kind in FoodAnimKind::ALL {
            let want = match kind {
                FoodAnimKind::Fish => 4,
                FoodAnimKind::Pop => 1,
                _ => 3,
            };
            for seed in 1..30 {
                let ev = run(kind, seed).0;
                let bites: Vec<_> = ev.iter().copied().filter(|e| matches!(e, EatEvent::Bite(_))).collect();
                assert_eq!(bites, (0..want).map(EatEvent::Bite).collect::<Vec<_>>());
                let n = ev.len();
                assert_eq!(&ev[n - 2..], &[EatEvent::Swallow, EatEvent::Done]);
                assert_eq!(ev.iter().filter(|e| **e == EatEvent::Done).count(), 1);
                let chews = ev.iter().filter(|e| **e == EatEvent::ChewTick).count();
                let (lo, hi) = kind.clip().chew_cycles;
                assert!((want * lo as usize..=want * hi as usize).contains(&chews));
            }
        }
    }

    #[test]
    fn cancel_at_every_phase_consumes_nothing() {
        for kind in FoodAnimKind::ALL {
            let proto = begin(kind, 9);
            for &(at, phase) in &proto.phases {
                for eps in [-0.004, 0.004] {
                    let mut a = proto.clone();
                    let mut ev = vec![];
                    let mut t = 0.0;
                    while t < at + eps {
                        let step = (at + eps - t).min(DT);
                        ev.extend(a.update(step).events);
                        t += step;
                    }
                    let done = ev.contains(&EatEvent::Done);
                    assert!(!done || phase == Phase::Lower);
                    ev.clear();
                    a.cancel(0.2);
                    a.cancel(0.2);
                    while a.is_active() {
                        ev.extend(a.update(DT).events);
                    }
                    assert_eq!(ev, if done { vec![] } else { vec![EatEvent::Cancelled] }, "{kind:?} {phase:?}");
                }
            }
        }
    }

    #[test]
    fn same_seed_same_motion() {
        for kind in FoodAnimKind::ALL {
            let go = |seed| {
                let mut a = begin(kind, seed);
                let mut v = vec![];
                while a.is_active() {
                    let o = a.update(DT);
                    v.push((o.pose.map(|p| (p.item_pos, p.item_rot)), o.events));
                }
                v
            };
            assert_eq!(go(5), go(5));
            assert_ne!(go(5), go(6));
        }
    }

    /// Нет рывков: полный проход и отмена, из разных прежних поз.
    #[test]
    fn continuous() {
        let rests = [
            Transform::from_xyz(0.30, -0.30, -0.50),
            Transform::from_xyz(0.21, -0.20, -0.50).with_rotation(Quat::from_euler(EulerRot::YXZ, 0.2, -0.3, 0.1)),
            Transform::from_xyz(0.25, -0.22, -0.48).with_rotation(Quat::from_euler(EulerRot::YXZ, -0.3, -0.6, 0.3)),
        ];
        let mut worst = (0.0f32, 0.0f32);
        for kind in FoodAnimKind::ALL {
            let grip = Grip::of(kind);
            for rest in &rests {
                for seed in 1..25 {
                    for cancel in [None, Some(0.1), Some(0.6), Some(1.0)] {
                        let mut a = begin(kind, seed);
                        let mut prev = grip.frame(rest);
                        while a.is_active() {
                            let (p, q) = grip.frame(rest);
                            a.set_existing(p, q);
                            if cancel.is_some_and(|c| a.elapsed() >= c) {
                                a.cancel(data::CANCEL_BLEND);
                            }
                            let o = a.update(DT);
                            // Улетевший остаток скрыт: на место он не возвращается.
                            if o.flicked {
                                break;
                            }
                            let now = o.pose.map_or(grip.frame(rest), |p| grip.frame(&grip.mix(rest, &p, o.weight)));
                            let (d, r) = (prev.0.distance(now.0), prev.1.angle_between(now.1).to_degrees());
                            worst = (worst.0.max(d), worst.1.max(r));
                            assert!(d < 0.02, "{kind:?} t={} {d}", a.t);
                            assert!(r < 6.0, "{kind:?} t={} {r}°", a.t);
                            prev = now;
                        }
                    }
                }
            }
        }
        println!("худший скачок {worst:?}");
    }

    #[test]
    fn item_stays_in_front_of_the_eyes() {
        for kind in FoodAnimKind::ALL {
            let mut a = begin(kind, 3);
            while a.is_active() {
                if let Some(p) = a.update(DT).pose {
                    assert!(p.item_pos.z <= data::NEAREST_Z + 1e-5);
                }
            }
        }
    }

    #[test]
    fn bites_shrink_the_model() {
        for (item, kind) in [(Item::Bread, FoodAnimKind::Bread), (Item::CookedFish, FoodAnimKind::Fish), (Item::Kelp, FoodAnimKind::Kelp)] {
            for side in 0..2 {
                let n = kind.clip().bites;
                let counts: Vec<usize> = (0..=n).map(|s| bitten(item, kind, side, s).map_or(0, |v| v.len())).collect();
                assert!(counts.windows(2).all(|w| w[1] < w[0]), "{item:?} {counts:?}");
                // От рыбы остаётся скелет, остальное съедено.
                assert_eq!(counts[n] > 0, kind == FoodAnimKind::Fish, "{item:?} {counts:?}");
            }
        }
    }

    #[test]
    fn foods_have_kinds() {
        let map: Vec<_> = Item::all().into_iter().filter_map(|i| i.food().map(|f| (i, f.anim))).collect();
        assert_eq!(&map[..3], &[(Item::CookedFish, FoodAnimKind::Fish), (Item::Bread, FoodAnimKind::Bread), (Item::Kelp, FoodAnimKind::Kelp)]);
        // Все блюда на месте: жареный улов и 11 прочих (с жёлудями, яблоком, редисом и мёдом).
        assert_eq!(map.len(), 3 + crate::fishing::species::Species::ALL.len() + 11);
    }
}
