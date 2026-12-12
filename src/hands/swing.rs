//! Процедурные удары инструментов (кирка, топор, меч, коса, лопата) в духе мода Punchy!
//!
//! Иерархия (см. `hands::spawn_view`): камера → `ViewRoot` (база в углу экрана, дыхание,
//! покачивание при ходьбе, отставание за мышью) → `HandPivot` (невидимое запястье: вся траектория
//! удара) → `HeldModel` (сам предмет, сдвинут так, что запястье в основании рукояти; сюда же
//! хлёсткий доворот кисти и пружинное отставание).
//!
//! Удар — 4 фазы на шкале t = 0..1: замах, удар (с выносом вперёд по дуге), импакт
//! (замирание + отскок), возврат. Повороты между ключевыми позами — slerp кватернионов.
//! Все числа — в `ToolAnimationConfig`.
//!
//! Оси камеры Bevy: −Z вперёд, +X вправо, +Y вверх. Углы в градусах, порядок YXZ:
//! yaw (+ влево), pitch (+ остриё назад/вверх, − вперёд/вниз), roll (завал на бок).

use bevy::prelude::*;
use std::f32::consts::PI;

// ---------- Easing: чистые функции на 0..1 ----------

pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

pub fn ease_in_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t
}

pub fn ease_in_expo(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 { 0.0 } else { (2.0f32).powf(10.0 * t - 10.0) }
}

pub fn ease_out_quart(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u * u
}

/// С лёгким перелётом за цель и возвратом. `s` — сила перелёта (1.70158 — классика).
pub fn ease_out_back(t: f32, s: f32) -> f32 {
    let u = t.clamp(0.0, 1.0) - 1.0;
    1.0 + (s + 1.0) * u * u * u + s * u * u
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StrikeEase {
    Cubic,
    /// Для настройки: самый взрывной разгон.
    #[allow(dead_code)]
    Expo,
    #[allow(dead_code)]
    OutQuart,
    /// Плавно разгоняется и тормозит (smoothstep).
    #[allow(dead_code)]
    Smooth,
}

impl StrikeEase {
    fn apply(self, u: f32) -> f32 {
        match self {
            StrikeEase::Cubic => ease_in_cubic(u),
            StrikeEase::Expo => ease_in_expo(u),
            StrikeEase::OutQuart => ease_out_quart(u),
            StrikeEase::Smooth => u * u * (3.0 - 2.0 * u),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RecoverEase {
    Cubic,
    /// EaseOutBack с силой перелёта.
    #[allow(dead_code)]
    Back(f32),
}

/// Ключевая поза запястья: сдвиг от базы (м, оси камеры) и углы (градусы: yaw, pitch, roll).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ToolPose {
    pub pos: Vec3,
    pub rot: Vec3,
}

pub const fn pose(pos: [f32; 3], yaw: f32, pitch: f32, roll: f32) -> ToolPose {
    ToolPose {
        pos: Vec3::new(pos[0], pos[1], pos[2]),
        rot: Vec3::new(yaw, pitch, roll),
    }
}

impl ToolPose {
    /// Поворот в осях камеры.
    pub fn quat(&self) -> Quat {
        let r = self.rot * (PI / 180.0);
        Quat::from_euler(EulerRot::YXZ, r.x, r.y, r.z)
    }
}

/// Готовая поза кадра: сдвиг, поворот запястья и сила хлыста кисти (0 — нет, 1 — полный).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sampled {
    pub pos: Vec3,
    pub rot: Quat,
    pub whip: f32,
}

impl Sampled {
    pub fn of(p: ToolPose) -> Sampled {
        Sampled { pos: p.pos, rot: p.quat(), whip: 0.0 }
    }

    fn mix(a: ToolPose, b: ToolPose, e: f32) -> Sampled {
        Sampled { pos: a.pos.lerp(b.pos, e), rot: a.quat().slerp(b.quat(), e), whip: 0.0 }
    }
}

/// Один удар: позы фаз и тайминг.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwingSpec {
    /// Длительность всего удара, с.
    pub secs: f32,
    /// Концы фаз на шкале 0..1: замах, удар, импакт (возврат до 1).
    pub phases: [f32; 3],
    pub idle: ToolPose,
    pub windup: ToolPose,
    /// Промежуточная точка удара (втыкание лопаты); `None` — без неё.
    pub through: Option<ToolPose>,
    pub strike: ToolPose,
    pub recoil: ToolPose,
    pub strike_ease: StrikeEase,
    pub recover_ease: RecoverEase,
    /// Вынос вперёд по дуге во время удара (м): z = −sin(t·π)·arc. 0 — по прямой.
    pub arc: f32,
    /// Хлёсткий доворот кисти (градусы yaw, pitch) с 70% удара, с перелётом.
    pub whip: Vec2,
    /// Замирание в точке удара, с (1–2 кадра = 0,02–0,04).
    pub hitstop: f32,
    /// Когда засчитать попадание (доля 0..1).
    pub impact: f32,
    /// Пружинное отставание предмета от вращения запястья.
    pub wrist_lag: f32,
    /// Дрожь рукояти во время замирания (градусы pitch, ±). 0 — без неё.
    pub shake: f32,
    /// Удар по формуле мода Punchy! (см. `Punchy`): поза = покой + смещение от прогресса.
    /// Тогда фазы, ключевые позы, хлыст и замирание не используются.
    pub punchy: Option<Punchy>,
}

/// Удары Punchy!: одна непрерывная формула от прогресса удара p = 0..1. Волны
/// f = sin(p·π) и f1 = sin(√p·π): √p даёт мгновенный резкий удар в начале и плавный возврат.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Punchy {
    /// Горизонтальный свинг справа налево (сейчас не используется: меч бьёт как коса).
    #[allow(dead_code)]
    Sword,
    /// Рубящий диагональный удар.
    Axe,
    /// Кирка и коса: вертикальный руб сверху вниз.
    Pick,
    /// Лопата: поддевание снизу вверх.
    Shovel,
}

impl Punchy {
    /// Смещение позиции (м, оси камеры) и поворота (рад: yaw, pitch, roll) в момент `p`.
    pub fn offset(self, p: f32) -> (Vec3, Vec3) {
        let p = p.clamp(0.0, 1.0);
        let f = (p * PI).sin();
        let f1 = (p.sqrt() * PI).sin();
        let r = |y: f32, x: f32, z: f32| Vec3::new(y.to_radians(), x.to_radians(), z.to_radians());
        match self {
            Punchy::Sword => (
                Vec3::new(-f1 * 0.42, (p.sqrt() * PI * 2.0).sin() * 0.08, -f * 0.22),
                r(f1 * 55.0, -f1 * 65.0, -f * 45.0),
            ),
            Punchy::Axe => (
                Vec3::new(-f1 * 0.28, f * 0.12 - f1 * 0.25, -f * 0.25),
                r(f1 * 30.0, -f1 * 80.0, -f1 * 25.0),
            ),
            Punchy::Pick => (
                // Подъём sin(1,5·π·p) к концу не гаснет сам (−0,18 при p = 1, рывок в покой),
                // поэтому умножен на (1 − p).
                Vec3::new(-f1 * 0.12, (p * PI * 1.5).sin() * 0.18 * (1.0 - p) - f1 * 0.22, -f * 0.28),
                r(f1 * 10.0, -f1 * 85.0, 0.0),
            ),
            Punchy::Shovel => (
                Vec3::new(-f1 * 0.15, -f * 0.12 + f1 * 0.25, -f * 0.25),
                r(f1 * 15.0, f1 * 55.0, f * 15.0),
            ),
        }
    }
}

impl SwingSpec {
    /// Поза в момент `t` (0..1).
    pub fn sample(&self, t: f32) -> Sampled {
        if let Some(k) = self.punchy {
            let (d, r) = k.offset(t);
            let rot = self.idle.quat() * Quat::from_euler(EulerRot::YXZ, r.x, r.y, r.z);
            return Sampled { pos: self.idle.pos + d, rot, whip: 0.0 };
        }
        let [p1, p2, p3] = self.phases;
        let t = t.clamp(0.0, 1.0);
        if t < p1 {
            return Sampled::mix(self.idle, self.windup, ease_out_cubic(t / p1));
        }
        if t < p2 {
            let u = (t - p1) / (p2 - p1);
            let e = self.strike_ease.apply(u);
            let mut s = match self.through {
                // Кривая через `through`: позиция квадратичная, поворот — двойной slerp.
                Some(mid) => {
                    let c = mid.pos * 2.0 - (self.windup.pos + self.strike.pos) * 0.5;
                    let a = self.windup.pos.lerp(c, e);
                    let b = c.lerp(self.strike.pos, e);
                    let (qa, qm, qb) = (self.windup.quat(), mid.quat(), self.strike.quat());
                    Sampled { pos: a.lerp(b, e), rot: qa.slerp(qm, e).slerp(qm.slerp(qb, e), e), whip: 0.0 }
                }
                None => Sampled::mix(self.windup, self.strike, e),
            };
            // Дуга вперёд: в середине удара предмет вынесен к центру экрана.
            s.pos.z -= (e * PI).sin() * self.arc;
            // Хлыст: с 70% удара кисть доворачивается с перелётом.
            if u > 0.7 {
                s.whip = ease_out_back((u - 0.7) / 0.3, 2.2);
            }
            return s;
        }
        if t < p3 {
            let hold = (self.hitstop / self.secs).min((p3 - p2) * 0.5);
            let u = ((t - p2 - hold) / (p3 - p2 - hold)).max(0.0);
            let mut s = Sampled::mix(self.strike, self.recoil, ease_out_cubic(u));
            s.whip = 1.0 - ease_out_cubic(u) * 0.5;
            // Упёрлись в дерево: рукоять мелко дрожит, затухая к концу замирания.
            let since = t - p2;
            if self.shake > 0.0 && since < hold {
                let fade = 1.0 - since / hold;
                let a = (since * self.secs * 2.0 * PI * 28.0).sin() * self.shake * fade;
                s.rot *= Quat::from_rotation_x(a.to_radians());
            }
            return s;
        }
        let u = (t - p3) / (1.0 - p3);
        let e = match self.recover_ease {
            RecoverEase::Cubic => ease_out_cubic(u),
            RecoverEase::Back(s) => ease_out_back(u, s),
        };
        let mut s = Sampled::mix(self.recoil, self.idle, e);
        s.whip = 0.5 * (1.0 - ease_out_cubic(u * 2.0));
        s
    }
}

/// Все параметры анимаций: «вес», скорость, углы. Меняй здесь.
#[derive(Resource, Clone, Debug)]
pub struct ToolAnimationConfig {
    /// База запястья в осях камеры (правый нижний угол).
    pub base: Vec3,
    pub pickaxe: SwingSpec,
    pub scythe: SwingSpec,
    pub axe: SwingSpec,
    /// Удар топором по дереву (Oxide): короткий тяжёлый удар сверху-вперёд в ствол.
    pub axe_chop: SwingSpec,
    pub sword: SwingSpec,
    pub shovel: SwingSpec,
    /// Пружина отставания: частота (Гц) и затухание (< 1 — с перелётом).
    pub lag_freq: f32,
    pub lag_damp: f32,
    /// Предел отставания, рад.
    pub lag_max: f32,
    /// Сколько секунд гасится разница поз, когда новый удар начат посреди прошлого.
    pub blend_secs: f32,
}

impl Default for ToolAnimationConfig {
    fn default() -> Self {
        let pick_idle = pose([0.0, 0.0, 0.0], 10.0, -15.0, 0.0);
        let sword_idle = pose([0.0, 0.0, 0.0], 8.0, -10.0, -8.0);
        let shovel_idle = pose([0.0, -0.04, 0.0], 0.0, -30.0, 15.0);
        // Удар Punchy!: ~0,35 с, попадание на пике волны f1 (√p = 0,5 → p = 0,25), повторный
        // клик после p = 0,35 начинает удар заново.
        let punchy = |idle: ToolPose, kind: Punchy, secs: f32| SwingSpec {
            secs,
            phases: [0.35, 0.35, 0.35],
            idle,
            windup: idle,
            through: None,
            strike: idle,
            recoil: idle,
            strike_ease: StrikeEase::Cubic,
            recover_ease: RecoverEase::Cubic,
            arc: 0.0,
            whip: Vec2::ZERO,
            hitstop: 0.0,
            impact: 0.25,
            wrist_lag: 0.03,
            shake: 0.0,
            punchy: Some(kind),
        };
        // Удар по дереву по промпту пользователя (Oxide / Phoenix Baker): без бокового замаха,
        // вся сила в pitch и выпаде вперёд-вниз. Сдвиги и углы — от позы покоя.
        let at = |d: [f32; 3], pitch: f32, roll: f32| {
            let mut p = pick_idle;
            p.pos += Vec3::from_array(d);
            p.rot.y += pitch;
            p.rot.z += roll;
            p
        };
        let axe_chop = SwingSpec {
            secs: 0.70,
            // Замах 0–0,22, удар до 0,38, упор и отскок до 0,55, возврат до 1.
            phases: [0.22, 0.38, 0.55],
            idle: pick_idle,
            // По промпту (0, +0,12, +0,08); с крупным топором он уходил за верх кадра.
            windup: at([0.0, 0.06, 0.03], 25.0, 0.0),
            through: None,
            strike: at([-0.08, -0.10, -0.28], -45.0, 8.0),
            recoil: at([-0.08, -0.10, -0.12], -25.0, 8.0),
            strike_ease: StrikeEase::Expo,
            recover_ease: RecoverEase::Cubic,
            arc: 0.0,
            whip: Vec2::ZERO,
            // Замирание 0,38–0,43 доли удара.
            hitstop: 0.05 * 0.70,
            impact: 0.38,
            wrist_lag: 0.02,
            shake: 2.0,
            punchy: None,
        };
        Self {
            base: Vec3::new(0.45, -0.35, -0.75),
            pickaxe: punchy(pick_idle, Punchy::Pick, 0.36),
            scythe: punchy(pick_idle, Punchy::Pick, 0.38),
            axe: punchy(pick_idle, Punchy::Axe, 0.36),
            axe_chop,
            // Пользователь: меч как коса (горизонтальный Punchy::Sword слишком «из Майнкрафта»).
            sword: punchy(sword_idle, Punchy::Pick, 0.38),
            shovel: punchy(shovel_idle, Punchy::Shovel, 0.38),
            lag_freq: 7.0,
            lag_damp: 0.45,
            lag_max: 0.35,
            blend_secs: 0.08,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easings_hit_ends() {
        for f in [ease_out_cubic, ease_in_cubic, ease_in_expo, ease_out_quart] {
            assert!(f(0.0).abs() < 1e-3 && (f(1.0) - 1.0).abs() < 1e-3);
        }
        assert!((ease_out_back(1.0, 1.7) - 1.0).abs() < 1e-5);
        // Перелёт за цель где-то посередине.
        assert!((0..100).any(|i| ease_out_back(i as f32 / 100.0, 1.7) > 1.0));
    }

    #[test]
    fn swings_start_and_end_idle_and_reach_strike() {
        let c = ToolAnimationConfig::default();
        for s in [c.pickaxe, c.scythe, c.axe, c.axe_chop, c.sword, c.shovel] {
            let idle = Sampled::of(s.idle);
            let a = s.sample(0.0);
            assert!(a.pos.distance(idle.pos) < 1e-4 && a.rot.angle_between(idle.rot) < 1e-3);
            let b = s.sample(1.0);
            assert!(b.pos.distance(idle.pos) < 1e-4 && b.rot.angle_between(idle.rot) < 1e-3);
            // Начало импакта — точно в позе удара (замирание держит её).
            let at = s.sample(s.phases[1] + 1e-4);

            assert!(s.punchy.is_some() || at.rot.angle_between(s.strike.quat()) < 0.02, "{at:?}");
            // Без разрывов: соседние кадры близко.
            for i in 0..400 {
                let (a, b) = (s.sample(i as f32 / 400.0), s.sample((i + 1) as f32 / 400.0));
                assert!(a.rot.angle_between(b.rot) < 0.3, "скачок на {i}: {a:?} {b:?}");
            }
        }
        // Удар по дереву: в замирании рукоять дрожит вокруг позы удара.
        let s = c.axe_chop;
        let shaken = (1..20).any(|i| s.sample(s.phases[1] + 0.002 * i as f32).rot.angle_between(s.strike.quat()) > 0.01);
        assert!(shaken);
    }
}
