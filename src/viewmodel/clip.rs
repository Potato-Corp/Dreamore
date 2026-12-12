//! Клипы анимации предмета в руке: ключевые позы на шкале 0..1, у каждого участка своя кривая,
//! события на долях клипа. Всё читается из RON (`assets/animations/*.ron`).
//!
//! Схема руки (оси камеры Bevy: +X вправо, +Y вверх, −Z вперёд):
//! - `arm` — ПЛЕЧО (ArmPivot): позиция в осях камеры и поворот. Поворот плеча уносит
//!   кулак с инструментом по дуге через весь экран.
//! - `tool` — ХВАТ (ToolPivot), дочерний плеча: `pos` — где кулак в осях руки (обычно (0, 0, −длина)),
//!   `rot` — поворот инструмента в кулаке. Точка хвата модели стоит ровно в начале ToolPivot.
//!
//! Углы — градусы (yaw, pitch, roll), один порядок для всего: `Quat::from_euler(YXZ, yaw, pitch, roll)`
//! = Ry · Rx · Rz. yaw + — вперёд уходит ВЛЕВО, pitch + — вперёд уходит ВВЕРХ, roll + — верх
//! (ось +Y) заваливается ВЛЕВО. Между ключами поворот — slerp, позиция — lerp.
//!
//! В ключе всё необязательно: что не задано, берётся из позы покоя (`rest`) предмета.
//! Файлы начинаются с `#![enable(implicit_some)]`, поэтому `arm: (rot: (55, 15, -25))` без Some().

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

/// Кривая участка между двумя ключами (задаётся у ключа, к которому идём).
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Default)]
pub enum Ease {
    Linear,
    /// Разгон: для ударов.
    InQuad,
    InCubic,
    InExpo,
    OutQuad,
    /// Торможение: для возвратов (по умолчанию).
    #[default]
    OutCubic,
    OutQuart,
    InOut,
    /// Торможение с перелётом за цель (импакт, «вес»): сила перелёта.
    OutBack(f32),
    /// Держать предыдущую позу до конца участка, потом прыжок (для ступенчатых кадров).
    Hold,
    /// Кривая Безье как в CSS: (x1, y1, x2, y2). y может выходить за 0..1 (перелёт).
    Bezier(f32, f32, f32, f32),
}

/// cubic-bezier(x1, y1, x2, y2) в точке x (0..1).
fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let c = |a: f32, b: f32, u: f32| 3.0 * a * u * (1.0 - u) * (1.0 - u) + 3.0 * b * u * u * (1.0 - u) + u * u * u;
    // x(u) монотонна при x1, x2 в 0..1: делим пополам.
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) * 0.5;
        if c(x1.clamp(0.0, 1.0), x2.clamp(0.0, 1.0), mid) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    c(y1, y2, (lo + hi) * 0.5)
}

impl Ease {
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::Linear => t,
            Ease::InQuad => t * t,
            Ease::InCubic => t * t * t,
            Ease::InExpo => {
                if t <= 0.0 {
                    0.0
                } else {
                    2f32.powf(10.0 * t - 10.0)
                }
            }
            Ease::OutQuad => 1.0 - (1.0 - t) * (1.0 - t),
            Ease::OutCubic => 1.0 - (1.0 - t).powi(3),
            Ease::OutQuart => 1.0 - (1.0 - t).powi(4),
            Ease::InOut => t * t * (3.0 - 2.0 * t),
            Ease::OutBack(s) => {
                let u = t - 1.0;
                1.0 + (s + 1.0) * u * u * u + s * u * u
            }
            Ease::Hold => {
                if t >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Ease::Bezier(x1, y1, x2, y2) => bezier(x1, y1, x2, y2, t),
        }
    }
}

fn one() -> f32 {
    1.0
}

fn is_one(v: &f32) -> bool {
    (*v - 1.0).abs() < 1e-6
}

pub type V3 = (f32, f32, f32);

/// Углы (yaw, pitch, roll) в градусах → кватернион (порядок YXZ, см. шапку файла).
pub fn euler(r: V3) -> Quat {
    Quat::from_euler(EulerRot::YXZ, r.0.to_radians(), r.1.to_radians(), r.2.to_radians())
}

/// Кватернион → углы (yaw, pitch, roll) в градусах.
#[cfg(test)]
pub fn degrees(q: Quat) -> V3 {
    let (y, x, z) = q.to_euler(EulerRot::YXZ);
    (y.to_degrees(), x.to_degrees(), z.to_degrees())
}

pub fn v3(v: V3) -> Vec3 {
    Vec3::new(v.0, v.1, v.2)
}

/// Часть позы в ключе: позиция (м) и углы (градусы). Не задано — из позы покоя.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct Part {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pos: Option<V3>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rot: Option<V3>,
}

/// Полная часть позы (в позе покоя).
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct Full {
    pub pos: V3,
    pub rot: V3,
}

/// Поза покоя предмета: плечо и хват.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
pub struct Rest {
    pub arm: Full,
    pub tool: Full,
}

impl Default for Rest {
    fn default() -> Self {
        Rest {
            arm: Full { pos: (0.30, -0.35, 0.05), rot: (-8.0, 0.0, 0.0) },
            tool: Full { pos: (0.0, 0.0, -0.75), rot: (0.0, 0.0, 0.0) },
        }
    }
}

impl Rest {
    pub fn pose(&self) -> RigPose {
        RigPose {
            arm_pos: v3(self.arm.pos),
            arm_rot: euler(self.arm.rot),
            tool_pos: v3(self.tool.pos),
            tool_rot: euler(self.tool.rot),
            scale: 1.0,
        }
    }
}

/// Ключевая поза клипа.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
pub struct Key {
    /// Доля клипа 0..1.
    pub t: f32,
    #[serde(default, skip_serializing_if = "is_default_part")]
    pub arm: Part,
    #[serde(default, skip_serializing_if = "is_default_part")]
    pub tool: Part,
    /// Множитель размера предмета (сплющивание на ударе и т. п.).
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub scale: f32,
    /// Кривая участка, который КОНЧАЕТСЯ этим ключом.
    #[serde(default)]
    pub ease: Ease,
    /// Своя кривая плеча и предплечья на этом участке (цепочка: плечо разгоняется раньше кисти
    /// и тормозит к удару). Нет — та же, что `ease`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arm_ease: Option<Ease>,
}

fn is_default_part(p: &Part) -> bool {
    *p == Part::default()
}

/// Событие клипа.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub enum ClipEvent {
    SwingStart,
    /// Кадр попадания: здесь и только здесь считается добыча/урон.
    ImpactFrame,
    SwingEnd,
    Sound(String),
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct ViewmodelClip {
    /// Длина клипа, с (до множителя скорости предмета).
    pub duration: f32,
    pub keys: Vec<Key>,
    #[serde(default)]
    pub events: Vec<(f32, ClipEvent)>,
    /// С какой доли новый клик сразу перебивает клип (1 — никогда; тогда работает буфер).
    #[serde(default = "one")]
    pub cancel: f32,
    /// Устарело (была дрожь рукояти в хитстопе), не используется.
    #[serde(default, skip_serializing)]
    pub shake: f32,
    /// Сплайн через ключи (кубический Эрмит, скорость на ключах непрерывна, повороты — в
    /// кватернионах), кривые `ease` не используются. Так сделаны все удары; осмотр — по-старому.
    #[serde(default)]
    pub spline: bool,
    /// Сколько секунд удар вливается из текущей позы и скорости руки (инерциализация).
    #[serde(default = "blend")]
    pub blend: f32,
    /// Доля, где начинается возврат в покой (с неё можно влиться в следующий удар).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recover: Option<f32>,
    /// Осмотр: доли клипа, когда глаза следят за клинком (камера чуть наклоняется к нему).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<(f32, f32)>,
    /// Осмотр: доли клипа, когда по клинку бежит блик (от хвата к острию), на конце — искра.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glint: Option<(f32, f32)>,
}

/// Осмотр на H (`assets/animations/inspect/<инструмент>.ron`): варианты и их клипы.
/// Клипы вливаются в `ToolAnim::clips`, играются тем же `feel::Driver`, что и удары.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct InspectSet {
    /// Имена клипов-вариантов: каждый раз случайный, не тот же, что в прошлый раз.
    pub variants: Vec<String>,
    /// Наклон камеры к клинку на осмотре, градусы (+ вверх).
    #[serde(default)]
    pub camera_pitch: f32,
    /// Пиксельный шлейф за кончиком на быстрых оборотах (выключить — false).
    #[serde(default = "yes")]
    pub afterimage: bool,
    /// С какой угловой скорости инструмента (°/с) рисуется шлейф.
    #[serde(default = "afterimage_speed")]
    pub afterimage_speed: f32,
    /// Сколько секунд рука возвращается в покой, если осмотр перебили (удар, бег, прыжок).
    #[serde(default = "cancel_blend")]
    pub cancel_blend: f32,
    /// Откуда по длине (доля от хвата до головы) начинает бежать блик.
    #[serde(default)]
    pub glint_from: f32,
    pub clips: HashMap<String, ViewmodelClip>,
}

fn blend() -> f32 {
    0.08
}

fn afterimage_speed() -> f32 {
    700.0
}

fn cancel_blend() -> f32 {
    0.15
}

/// Настройки осмотра без клипов (клипы уже в `ToolAnim::clips`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct InspectInfo {
    pub variants: Vec<String>,
    pub camera_pitch: f32,
    pub afterimage: bool,
    pub afterimage_speed: f32,
    pub cancel_blend: f32,
    pub glint_from: f32,
}

/// Поза руки в осях камеры: плечо и хват (хват — в осях плеча).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RigPose {
    pub arm_pos: Vec3,
    pub arm_rot: Quat,
    pub tool_pos: Vec3,
    pub tool_rot: Quat,
    pub scale: f32,
}

impl Default for RigPose {
    fn default() -> Self {
        Rest::default().pose()
    }
}

impl RigPose {
    /// Плечо и предплечье — по `ea`, кисть (поворот инструмента) и размер — по `e`.
    pub fn lerp2(&self, b: &RigPose, ea: f32, e: f32) -> RigPose {
        RigPose {
            arm_pos: self.arm_pos.lerp(b.arm_pos, ea),
            arm_rot: self.arm_rot.slerp(b.arm_rot, ea),
            tool_pos: self.tool_pos.lerp(b.tool_pos, ea),
            tool_rot: self.tool_rot.slerp(b.tool_rot, e),
            scale: self.scale + (b.scale - self.scale) * e,
        }
    }

    pub fn lerp(&self, b: &RigPose, e: f32) -> RigPose {
        RigPose {
            arm_pos: self.arm_pos.lerp(b.arm_pos, e),
            arm_rot: self.arm_rot.slerp(b.arm_rot, e),
            tool_pos: self.tool_pos.lerp(b.tool_pos, e),
            tool_rot: self.tool_rot.slerp(b.tool_rot, e),
            scale: self.scale + (b.scale - self.scale) * e,
        }
    }

    /// Точка в осях модели (от точки хвата) → оси камеры.
    pub fn to_camera(self, p: Vec3) -> Vec3 {
        self.arm_pos + self.arm_rot * (self.tool_pos + self.tool_rot * p)
    }

    /// Разница `self − from` (позиции — вычитанием, повороты — вектором поворота from → self).
    pub fn delta(&self, from: &RigPose) -> RigDelta {
        RigDelta {
            arm_pos: self.arm_pos - from.arm_pos,
            arm_rot: log(self.arm_rot * from.arm_rot.inverse()),
            tool_pos: self.tool_pos - from.tool_pos,
            tool_rot: log(self.tool_rot * from.tool_rot.inverse()),
            scale: self.scale - from.scale,
        }
    }

    /// Поза, сдвинутая на `d` (обратное к `delta`).
    pub fn plus(&self, d: &RigDelta) -> RigPose {
        RigPose {
            arm_pos: self.arm_pos + d.arm_pos,
            arm_rot: (Quat::from_scaled_axis(d.arm_rot) * self.arm_rot).normalize(),
            tool_pos: self.tool_pos + d.tool_pos,
            tool_rot: (Quat::from_scaled_axis(d.tool_rot) * self.tool_rot).normalize(),
            scale: self.scale + d.scale,
        }
    }
}

/// Разница или скорость позы: сдвиги (м) и векторы поворота (рад) плеча и хвата.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct RigDelta {
    pub arm_pos: Vec3,
    pub arm_rot: Vec3,
    pub tool_pos: Vec3,
    pub tool_rot: Vec3,
    pub scale: f32,
}

impl RigDelta {
    /// self·a + b·k.
    pub fn mad(&self, a: f32, b: &RigDelta, k: f32) -> RigDelta {
        RigDelta {
            arm_pos: self.arm_pos * a + b.arm_pos * k,
            arm_rot: self.arm_rot * a + b.arm_rot * k,
            tool_pos: self.tool_pos * a + b.tool_pos * k,
            tool_rot: self.tool_rot * a + b.tool_rot * k,
            scale: self.scale * a + b.scale * k,
        }
    }

    pub fn scaled(&self, k: f32) -> RigDelta {
        self.mad(k, &RigDelta::default(), 0.0)
    }
}

/// Вектор поворота кватерниона по кратчайшему пути.
pub fn log(q: Quat) -> Vec3 {
    let q = if q.w < 0.0 { -q } else { q };
    q.to_scaled_axis()
}

/// Кубический Эрмит на [0, 1]: значения a, b и наклоны ma, mb (уже умноженные на длину участка).
fn hermite(u: f32) -> (f32, f32, f32, f32) {
    let (u2, u3) = (u * u, u * u * u);
    (2.0 * u3 - 3.0 * u2 + 1.0, u3 - 2.0 * u2 + u, -2.0 * u3 + 3.0 * u2, u3 - u2)
}

/// Монотонность (как у Фрича—Карлсона, но для вектора целиком): где движение разворачивается
/// (соседние участки смотрят в разные стороны) — наклон 0, рука встаёт в крайней точке без
/// перелёта; и наклон не длиннее 3× меньшего соседа. По отдельным осям не режем: у поворотов
/// оси меняют знак в разных ключах, и скорость бы дёргалась.
trait Mono: Copy {
    fn mono(d0: Self, d1: Self, avg: Self) -> Self;
}

impl Mono for f32 {
    fn mono(d0: f32, d1: f32, avg: f32) -> f32 {
        if d0 * d1 <= 0.0 {
            0.0
        } else {
            let m = 3.0 * d0.abs().min(d1.abs());
            avg.clamp(-m, m)
        }
    }
}

impl Mono for Vec3 {
    fn mono(d0: Vec3, d1: Vec3, avg: Vec3) -> Vec3 {
        if d0.dot(d1) <= 0.0 {
            Vec3::ZERO
        } else {
            avg.clamp_length_max(3.0 * d0.length().min(d1.length()))
        }
    }
}

/// Наклон в узле по неравномерной разности соседей (Катмулл—Ром, монотонный); в конце клипа —
/// ноль (рука останавливается в покое), в начале — по первому участку (удар может начаться с ходу).
fn slope<T: Mono + std::ops::Mul<f32, Output = T> + std::ops::Add<Output = T> + Default>(i: usize, n: usize, ts: &[f32], d: &dyn Fn(usize) -> T) -> T {
    if i + 1 >= n {
        return T::default();
    }
    let h1 = (ts[i + 1] - ts[i]).max(1e-5);
    let d1 = d(i) * (1.0 / h1);
    if i == 0 {
        return d1;
    }
    let h0 = (ts[i] - ts[i - 1]).max(1e-5);
    let d0 = d(i - 1) * (1.0 / h0);
    T::mono(d0, d1, d0 * (h1 / (h0 + h1)) + d1 * (h0 / (h0 + h1)))
}

/// Поза сплайна в доле `t` через позы `p` в долях `ts`.
fn spline(ts: &[f32], p: &[RigPose], t: f32) -> RigPose {
    let n = p.len();
    if n == 0 {
        return RigPose::default();
    }
    if t <= ts[0] || n == 1 {
        return p[0];
    }
    if t >= ts[n - 1] {
        return p[n - 1];
    }
    let i = (0..n - 1).find(|&i| t <= ts[i + 1]).unwrap_or(n - 2);
    let h = (ts[i + 1] - ts[i]).max(1e-5);
    let u = (t - ts[i]) / h;
    let (_, h10, h01, h11) = hermite(u);
    let (a, b) = (&p[i], &p[i + 1]);
    let vec = |f: &dyn Fn(&RigPose) -> Vec3| {
        let d = |k: usize| f(&p[k + 1]) - f(&p[k]);
        let (ma, mb) = (slope(i, n, ts, &d), slope(i + 1, n, ts, &d));
        f(a) + d(i) * h01 + ma * (h10 * h) + mb * (h11 * h)
    };
    let rot = |f: &dyn Fn(&RigPose) -> Quat| {
        let d = |k: usize| log(f(&p[k + 1]) * f(&p[k]).inverse());
        let (ma, mb) = (slope(i, n, ts, &d), slope(i + 1, n, ts, &d));
        let r = d(i) * h01 + ma * (h10 * h) + mb * (h11 * h);
        (Quat::from_scaled_axis(r) * f(a)).normalize()
    };
    let sc = {
        let d = |k: usize| p[k + 1].scale - p[k].scale;
        let (ma, mb) = (slope(i, n, ts, &d), slope(i + 1, n, ts, &d));
        a.scale + d(i) * h01 + ma * (h10 * h) + mb * (h11 * h)
    };
    let _ = b;
    RigPose {
        arm_pos: vec(&|x| x.arm_pos),
        arm_rot: rot(&|x| x.arm_rot),
        tool_pos: vec(&|x| x.tool_pos),
        tool_rot: rot(&|x| x.tool_rot),
        scale: sc,
    }
}

/// Значение ключа с размахом `amp` от позы покоя: позиции — доля пути, повороты — доля
/// поворота от покоя к ключу по кратчайшему пути (не по углам Эйлера).
fn resolve(k: &Key, rest: &Rest, amp: f32) -> RigPose {
    let mix = |r: V3, v: Option<V3>| match v {
        Some(v) => (r.0 + (v.0 - r.0) * amp, r.1 + (v.1 - r.1) * amp, r.2 + (v.2 - r.2) * amp),
        None => r,
    };
    let turn = |r: V3, v: Option<V3>| match v {
        Some(v) => {
            let a = euler(r);
            let mut d = a.inverse() * euler(v);
            if d.w < 0.0 {
                d = -d;
            }
            a * Quat::from_scaled_axis(d.to_scaled_axis() * amp)
        }
        None => euler(r),
    };
    RigPose {
        arm_pos: v3(mix(rest.arm.pos, k.arm.pos)),
        arm_rot: turn(rest.arm.rot, k.arm.rot),
        tool_pos: v3(mix(rest.tool.pos, k.tool.pos)),
        tool_rot: turn(rest.tool.rot, k.tool.rot),
        scale: 1.0 + (k.scale - 1.0) * amp.min(1.0),
    }
}

impl ViewmodelClip {
    /// Поза в доле `t`; `amp` — размах (множитель отклонения от покоя).
    pub fn sample(&self, t: f32, rest: &Rest, amp: f32) -> RigPose {
        let t = t.clamp(0.0, 1.0);
        let Some(first) = self.keys.first() else {
            return rest.pose();
        };
        if self.spline {
            let ts: Vec<f32> = self.keys.iter().map(|k| k.t).collect();
            let p: Vec<RigPose> = self.keys.iter().map(|k| resolve(k, rest, amp)).collect();
            return spline(&ts, &p, t);
        }
        if t <= first.t {
            return resolve(first, rest, amp);
        }
        for w in self.keys.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            if t <= b.t {
                let span = (b.t - a.t).max(1e-5);
                let u = (t - a.t) / span;
                let e = b.ease.apply(u);
                let ea = b.arm_ease.map_or(e, |x| x.apply(u));
                return resolve(a, rest, amp).lerp2(&resolve(b, rest, amp), ea, e);
            }
        }
        self.keys.last().map_or_else(|| rest.pose(), |k| resolve(k, rest, amp))
    }

    /// Доля первого события `ImpactFrame`.
    pub fn impact(&self) -> Option<f32> {
        self.events.iter().find(|(_, e)| *e == ClipEvent::ImpactFrame).map(|(t, _)| *t)
    }

    /// Где кончается замах: ключ перед кадром удара (без удара — 0).
    pub fn windup_end(&self) -> f32 {
        let Some(i) = self.impact() else {
            return 0.0;
        };
        self.keys.iter().rev().find(|k| k.t < i - 1e-4).map_or(0.0, |k| k.t)
    }
}

/// Как выбирать вариант удара из списка.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VariationPolicy {
    /// По очереди (по умолчанию).
    #[default]
    Alternate,
    /// По нормали цели: пол/потолок — первый (сверху), стена — второй (тычок).
    ByTargetNormal,
    Random,
}

/// Чем предмет проверяет попадание (пока все удары считаются лучом из глаз в mining;
/// форма передаётся в `ToolImpact` для будущих существ).
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Default)]
pub enum HitShape {
    /// Луч: длина, м.
    Ray(f32),
    /// Дуга перед игроком: угол (градусы), дальность (м).
    Arc(f32, f32),
    /// Конус: угол (градусы), дальность (м).
    Cone(f32, f32),
    #[default]
    Default,
}

/// Данные предмета: поза покоя, размах, скорость, варианты и все клипы.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct ToolAnim {
    #[serde(default)]
    pub rest: Rest,
    /// Сдвиг модели от точки хвата (м, оси модели).
    #[serde(default)]
    pub grip: V3,
    /// Сколько клеток модели от низа рукояти до хвата. `None` — как в коде.
    #[serde(default)]
    pub pivot: Option<f32>,
    /// Множитель размаха всех клипов.
    #[serde(default = "one")]
    pub amplitude: f32,
    /// Множитель скорости: длина клипа делится на него (это же и перезарядка).
    #[serde(default = "one")]
    pub speed: f32,
    #[serde(default)]
    pub policy: VariationPolicy,
    /// Обычные удары (имена клипов).
    pub variations: Vec<String>,
    /// Удары по дереву (пальме); пусто — те же, что обычно.
    #[serde(default)]
    pub on_tree: Vec<String>,
    /// Политика для ударов по дереву.
    #[serde(default)]
    pub tree_policy: VariationPolicy,
    #[serde(default)]
    pub hit: HitShape,
    /// Сколько секунд после удара чередование ещё помнит сторону (дальше — снова первый вариант).
    /// 0 — всегда по очереди.
    #[serde(default)]
    pub reset_after: f32,
    /// Вес и «живость» инструмента (feel.rs).
    #[serde(default)]
    pub feel: Feel,
    pub clips: HashMap<String, ViewmodelClip>,
    /// Осмотр на H (из отдельного файла, см. `InspectSet`).
    #[serde(skip)]
    pub inspect: Option<InspectInfo>,
}

/// Вес и инерция инструмента: из них — отставание головы, перелёт, отдача, связь с телом.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct Feel {
    /// Масса, кг, и длина, м: тяжёлый длинный — сильнее отстаёт, перелетает и отдаёт.
    pub mass: f32,
    pub length: f32,
    /// Множитель скорости взмаха (длина клипа делится на него).
    pub swing_speed: f32,
    /// Пружина поворота инструмента относительно кисти: частота, Гц, и затухание (< 1 — с перелётом).
    pub spring_hz: f32,
    pub spring_damp: f32,
    /// Цепочка: на сколько секунд плечо и предплечье опережают кисть (кисть — последняя).
    pub lead_arm: f32,
    pub lead_forearm: f32,
    /// Отдача на камне, градусы (по дереву и земле меньше, по воздуху нет).
    pub recoil: f32,
    /// После попадания по камню инструмент «вязнет» у точки удара (0..1).
    pub stick: f32,
    /// Перенос веса тела в сторону взмаха, м, и доворот камеры за взмахом, градусы.
    pub body: f32,
    pub camera: f32,
}

impl Default for Feel {
    fn default() -> Self {
        Feel {
            mass: 1.2,
            length: 0.7,
            swing_speed: 1.0,
            spring_hz: 9.0,
            spring_damp: 0.5,
            lead_arm: 0.04,
            lead_forearm: 0.02,
            recoil: 8.0,
            stick: 0.6,
            body: 0.02,
            camera: 0.7,
        }
    }
}

impl Feel {
    /// Инерция относительно «среднего» инструмента (1,2 кг, 0,7 м).
    pub fn inertia(&self) -> f32 {
        (self.mass * self.length * self.length / (1.2 * 0.49)).clamp(0.2, 5.0)
    }
}

impl ToolAnim {
    /// Добавить осмотр: клипы — к остальным, настройки — в `inspect`.
    pub fn add_inspect(&mut self, set: InspectSet) {
        self.inspect = Some(InspectInfo {
            variants: set.variants,
            camera_pitch: set.camera_pitch,
            afterimage: set.afterimage,
            afterimage_speed: set.afterimage_speed,
            cancel_blend: set.cancel_blend,
            glint_from: set.glint_from,
        });
        self.clips.extend(set.clips);
    }

    /// Имена всех клипов по порядку: сначала обычные, потом по дереву, потом остальные.
    pub fn clip_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.variations.clone();
        for n in &self.on_tree {
            if !v.contains(n) {
                v.push(n.clone());
            }
        }
        let mut rest: Vec<&String> = self.clips.keys().filter(|k| !v.contains(k)).collect();
        rest.sort();
        v.extend(rest.into_iter().cloned());
        v
    }

    /// Какой клип играть: список (обычный или по дереву) и политика.
    pub fn choose(&self, on_tree: bool, counter: usize, normal: Option<Vec3>, roll: f32) -> Option<String> {
        let (list, policy) = if on_tree && !self.on_tree.is_empty() {
            (&self.on_tree, self.tree_policy)
        } else {
            (&self.variations, self.policy)
        };
        if list.is_empty() {
            return None;
        }
        let i = match policy {
            VariationPolicy::Alternate => counter % list.len(),
            VariationPolicy::Random => ((roll.clamp(0.0, 0.9999)) * list.len() as f32) as usize,
            VariationPolicy::ByTargetNormal => match normal {
                Some(n) if n.y.abs() > 0.6 => 0,
                Some(_) => 1.min(list.len() - 1),
                None => counter % list.len(),
            },
        };
        list.get(i).cloned()
    }

    /// Поза клипа `name` в доле `t` (без клипа — покой).
    #[cfg(test)]
    pub fn pose(&self, name: &str, t: f32) -> RigPose {
        match self.clips.get(name) {
            Some(c) => c.sample(t, &self.rest, self.amplitude),
            None => self.rest.pose(),
        }
    }
}

/// Процедурные слои поверх клипов (множители прежних покачиваний).
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
pub struct Layers {
    #[serde(default = "one")]
    pub bob: f32,
    #[serde(default = "one")]
    pub breathe: f32,
    #[serde(default = "one")]
    pub sway: f32,
    #[serde(default = "one")]
    pub land: f32,
    /// Множитель всех слоёв, пока идёт удар (чтобы не прятать клип).
    #[serde(default = "one")]
    pub during_swing: f32,
    /// Дрожь кисти в покое (0,2–0,5°) и медленный перенос веса.
    #[serde(default = "one")]
    pub tremor: f32,
    #[serde(default = "one")]
    pub weight_shift: f32,
}

impl Default for Layers {
    fn default() -> Self {
        Layers { bob: 1.0, breathe: 1.0, sway: 1.0, land: 1.0, during_swing: 1.0, tremor: 1.0, weight_shift: 1.0 }
    }
}

/// Общие множители «живости» ударов (0 — выключить).
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct FeelMix {
    /// Цепочка тело → плечо → предплечье → кисть (опережение слоёв).
    pub chain: f32,
    /// Пружина инструмента в кисти (отставание и перелёт головы).
    pub spring: f32,
    /// Отдача, сжатие и дрожь руки при попадании.
    pub impact: f32,
    /// Разброс каждого удара (скорость ±6%, размах ±8%, высота, крен ±3°).
    pub variation: f32,
    /// Усталость: после многих ударов подряд замах медленнее и ниже.
    pub fatigue: f32,
    /// Перенос веса тела и доворот камеры во время удара.
    pub body: f32,
    pub camera: f32,
}

impl Default for FeelMix {
    fn default() -> Self {
        FeelMix { chain: 1.0, spring: 1.0, impact: 1.0, variation: 1.0, fatigue: 1.0, body: 1.0, camera: 1.0 }
    }
}

/// Общие настройки (`assets/animations/common.ron`).
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Common {
    /// Своя камера руки: рука не залезает в стены, свой угол обзора.
    #[serde(default = "yes")]
    pub own_camera: bool,
    /// Угол обзора камеры руки, градусы.
    pub fov: f32,
    /// 0 — плавно; иначе время позы квантуется до стольких кадров в секунду (рубленый вид).
    #[serde(default)]
    pub pose_step_fps: f32,
    /// Хитстоп: не заморозка, а плавное замедление часов клипа.
    #[serde(default)]
    pub hitstop: Hitstop,
    /// Клик в последние столько долей клипа ставит следующий удар в очередь.
    pub buffer: f32,
    /// Множитель толчка камеры при попадании.
    #[serde(default = "one")]
    pub kick: f32,
    #[serde(default)]
    pub layers: Layers,
    #[serde(default)]
    pub feel: FeelMix,
}

fn yes() -> bool {
    true
}

/// Хитстоп: часы клипа 1 → `slow` за `ramp_in` с, держатся `hold` с (у камня — `hold_hard`),
/// возвращаются к 1 за `ramp_out` с.
#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct Hitstop {
    pub slow: f32,
    pub ramp_in: f32,
    pub hold: f32,
    pub hold_hard: f32,
    pub ramp_out: f32,
}

impl Default for Hitstop {
    fn default() -> Self {
        Hitstop { slow: 0.05, ramp_in: 0.02, hold: 0.04, hold_hard: 0.06, ramp_out: 0.06 }
    }
}

impl Hitstop {
    /// Множитель часов через `since` с после попадания; `hold` — сколько держать.
    pub fn scale(&self, since: f32, hold: f32) -> f32 {
        let smooth = |x: f32| {
            let x = x.clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x)
        };
        let s = self.slow.clamp(0.0, 1.0);
        if since < self.ramp_in {
            1.0 + (s - 1.0) * smooth(since / self.ramp_in.max(1e-4))
        } else if since < self.ramp_in + hold {
            s
        } else {
            s + (1.0 - s) * smooth((since - self.ramp_in - hold) / self.ramp_out.max(1e-4))
        }
    }

    pub fn total(&self, hold: f32) -> f32 {
        self.ramp_in + hold + self.ramp_out
    }
}

impl Default for Common {
    fn default() -> Self {
        Common {
            own_camera: true,
            fov: 65.0,
            pose_step_fps: 0.0,
            hitstop: Hitstop::default(),
            buffer: 0.2,
            kick: 1.0,
            layers: Layers::default(),
            feel: FeelMix::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip() -> ViewmodelClip {
        ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(
                "(duration: 0.5, keys: [(t: 0.0), (t: 0.4, arm: (rot: (40.0, 0.0, 0.0)), tool: (pos: (0.0, 0.1, -0.75)), ease: InCubic), (t: 1.0)],
                  events: [(0.0, SwingStart), (0.4, ImpactFrame), (0.9, SwingEnd)])",
            )
            .expect("clip")
    }

    #[test]
    fn sample_hits_keys_and_ends_at_rest() {
        let c = clip();
        let rest = Rest::default();
        let r = rest.pose();
        let a = c.sample(0.0, &rest, 1.0);
        assert!(a.arm_rot.angle_between(r.arm_rot) < 1e-4);
        let m = c.sample(0.4, &rest, 1.0);
        assert!((m.tool_pos.y - 0.1).abs() < 1e-4);
        // Задан только yaw плеча: pitch и roll — нули, а не углы покоя.
        assert!((degrees(m.arm_rot).0 - 40.0).abs() < 1e-2);
        // Не заданное в ключе берётся из покоя.
        assert!((m.arm_pos - r.arm_pos).length() < 1e-5);
        let e = c.sample(1.0, &rest, 1.0);
        assert!((e.tool_pos - r.tool_pos).length() < 1e-5);
        // Размах удваивает отклонение от покоя.
        let y = degrees(c.sample(0.4, &rest, 2.0).arm_rot).0;
        assert!((y - (rest.arm.rot.0 + 2.0 * (40.0 - rest.arm.rot.0))).abs() < 1e-2, "{y}");
    }

    #[test]
    fn euler_convention() {
        // yaw + — вперёд влево, pitch + — вверх, roll + — верх влево.
        assert!((euler((90.0, 0.0, 0.0)) * Vec3::NEG_Z - Vec3::NEG_X).length() < 1e-5);
        assert!((euler((0.0, 90.0, 0.0)) * Vec3::NEG_Z - Vec3::Y).length() < 1e-5);
        assert!((euler((0.0, 0.0, 90.0)) * Vec3::Y - Vec3::NEG_X).length() < 1e-5);
        let d = degrees(euler((30.0, -20.0, 10.0)));
        assert!((d.0 - 30.0).abs() < 1e-3 && (d.1 + 20.0).abs() < 1e-3 && (d.2 - 10.0).abs() < 1e-3);
    }

    #[test]
    fn eases_hit_ends() {
        for e in [Ease::Linear, Ease::InQuad, Ease::InCubic, Ease::InExpo, Ease::OutQuad, Ease::OutCubic, Ease::OutQuart, Ease::InOut, Ease::OutBack(1.7), Ease::Bezier(0.6, 0.0, 0.9, 0.4), Ease::Bezier(0.1, 0.9, 0.3, 1.1)] {
            assert!(e.apply(0.0).abs() < 1e-3 && (e.apply(1.0) - 1.0).abs() < 1e-3, "{e:?}");
        }
    }
}
