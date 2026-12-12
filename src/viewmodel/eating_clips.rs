//! Числа движений еды — только таблицы, без логики (логика в `eating.rs`). Файл можно заменить целиком.
//!
//! Поза `P` = [x, y, z, pitch, yaw, roll, рука pitch, рука yaw, рука roll], метры и градусы, оси камеры
//! (x вправо, y вверх, −z вперёд). pitch < 0 — верх предмета к глазам, yaw > 0 — влево, roll > 0 — верх влево.
//! `mouth` — сама поза, остальные позы — добавки к ней (или к точке пути). Длительности фаз — доли:
//! вся последовательность масштабируется ровно до `eat_time`.
//! Срезы (`Cut`) — в долях габарита модели: −1..1 по каждой оси, r — доля большей полуоси.

use super::eating::{ChewAmp, Cut, Feedback, Flick, FoodClip, P, Wobble};

/// Разброс поз и скорости фаз.
pub const POSE_VAR: f32 = 0.05;
pub const SPEED_VAR: f32 = 0.04;
pub const BLEND_IN: f32 = 0.15;
pub const BLEND_OUT: f32 = 0.2;
pub const CANCEL_BLEND: f32 = 0.2;
/// Повороты отстают от положения, с.
pub const ROT_LAG: f32 = 0.02;
/// Ближе к камере предмет не подходит.
pub const NEAREST_Z: f32 = -0.22;
pub const EAT_CAMERA_FEEDBACK: bool = true;

/// Покой, если прежняя поза ещё неизвестна.
pub const REST: P = [0.30, -0.30, -0.50, 20.0, -15.0, 10.0, 0.0, 0.0, 0.0];
/// Рука провожает отброшенный остаток: середина и конец броска.
pub const FLICK_HAND: [P; 2] = [[0.0, -0.02, -0.04, 12.0, 0.0, 0.0, 8.0, 0.0, 0.0], [0.0, -0.025, -0.03, 8.0, 0.0, 0.0, 5.0, 0.0, 0.0]];

const FEEDBACK: Feedback = Feedback { chew_y: 0.002, swallow_dip: 0.012, swallow_secs: 0.25, sip_tilt: 0.0 };
const CHEW: ChewAmp = ChewAmp { y: 0.006, pitch: 1.2 };

const BREAD: FoodClip = FoodClip {
    eat_time: 3.2,
    bites: 3,
    raise: 0.42,
    anticipate_secs: 0.12,
    bite_secs: 0.08,
    chew_hz: 5.5,
    chew_cycles: (2, 4),
    swallow_secs: 0.40,
    lower: 0.60,
    // Стартовое (0.04, −0.20, −0.30, −25°) поднято на 6 см: иначе хлеб почти весь под нижним краем экрана.
    mouth: [0.04, -0.14, -0.30, -25.0, 0.0, 0.0, 10.0, 8.0, 6.0],
    raise_dip: [0.004, -0.012, 0.008, 3.0, 0.0, -2.0, 0.0, 0.0, 0.0],
    raise_mid: [0.02, 0.015, 0.0, 4.0, 4.0, 14.0, 0.0, 0.0, 6.0],
    overshoot: [0.0, 0.008, 0.006, -3.0, 0.0, -2.0, 0.0, 0.0, 0.0],
    anticipate: [0.0, -0.002, -0.010, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    bite: [0.0, 0.010, 0.018, -5.0, 0.0, 0.0, 2.0, 0.0, 0.0],
    tear: [0.0, -0.010, -0.010, 4.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    // Кусает то левый, то правый верхний угол: предмет подаётся этим углом к середине.
    side: [0.022, 0.0, 0.0, 0.0, 5.0, 5.0, 0.0, 3.0, 2.0],
    per_bite: [0.0, 0.008, 0.004, -2.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    swallow: [0.0, -0.020, -0.004, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    lower_dip: [0.0, 0.006, 0.0, -2.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    chew: CHEW,
    wobble: None,
    flick: None,
    cuts: &[Cut::Sphere { c: [-0.9, 0.8, 0.8], r: 0.85 }, Cut::Sphere { c: [0.85, 0.8, 0.8], r: 0.80 }, Cut::All],
    inner: Some([1.0, 0.82, 0.46]),
    skeleton: false,
    model_euler: [0.0, 0.0, 0.0],
    pivot: [0.0, 0.0, 0.0],
    scale: 1.0,
    crumbs: &[[0.86, 0.58, 0.28], [0.74, 0.46, 0.20], [0.96, 0.84, 0.58]],
    crumb_count: (6, 10),
    steam: &[],
    drops: &[],
    camera: FEEDBACK,
    sounds: ["eat_bread_bite", "eat_chew", "eat_swallow", "eat_done"],
};

const FISH: FoodClip = FoodClip {
    eat_time: 4.0,
    bites: 4,
    raise: 0.45,
    // Держит за хвост (справа снизу), голова наискось к центру.
    mouth: [0.10, -0.19, -0.36, 0.0, 0.0, 32.0, 8.0, 10.0, 10.0],
    raise_mid: [0.02, 0.02, 0.0, 0.0, 6.0, 8.0, 0.0, 0.0, 8.0],
    bite: [0.0, 0.010, 0.018, -4.0, 0.0, 2.0, 2.0, 0.0, 0.0],
    tear: [0.010, -0.016, -0.020, 5.0, 0.0, -4.0, 0.0, 0.0, 0.0],
    side: [0.006, 0.0, 0.0, 0.0, 4.0, 2.0, 0.0, 0.0, 0.0],
    per_bite: [-0.014, 0.022, 0.004, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    // Скелет: отвести назад, бросить вперёд-вниз за кадр.
    flick: Some(Flick { secs: 0.25, windup_secs: 0.16, windup: [0.0, 0.015, 0.02, -8.0, 0.0, 0.0, -4.0, 0.0, 0.0], throw: [0.02, -0.40, -0.15], spin: -120.0 }),
    cuts: &[
        Cut::Sphere { c: [0.0, 0.67, -1.0], r: 0.45 },
        Cut::Sphere { c: [0.0, 0.67, -0.55], r: 0.45 },
        Cut::Sphere { c: [0.0, 0.67, -0.05], r: 0.50 },
        Cut::All,
    ],
    inner: Some([0.97, 0.90, 0.78]),
    skeleton: true,
    model_euler: [90.0, 0.0, 0.0],
    pivot: [0.0, 0.04, 0.12],
    crumbs: &[[0.86, 0.52, 0.22], [0.52, 0.26, 0.10], [0.97, 0.90, 0.78]],
    steam: &[0.15, 0.38, 0.62, 0.88],
    sounds: ["eat_fish_bite", "eat_chew", "eat_swallow", "eat_done"],
    ..BREAD
};

const KELP: FoodClip = FoodClip {
    eat_time: 3.2,
    bites: 3,
    // Рука сверху, полоса висит вниз; с каждым укусом снизу рука опускается.
    mouth: [0.05, 0.05, -0.36, -6.0, 0.0, 4.0, 12.0, 6.0, 4.0],
    raise_mid: [0.02, 0.02, 0.0, 6.0, 0.0, -6.0, 0.0, 0.0, 0.0],
    // Втягивает: рука коротко опускается к губам.
    bite: [0.0, -0.016, 0.014, -3.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    tear: [0.0, 0.014, -0.008, 4.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    side: [0.006, 0.0, 0.0, 0.0, 3.0, 2.0, 0.0, 0.0, 0.0],
    per_bite: [0.0, -0.065, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    wobble: Some(Wobble { degrees: 8.0, hz: 1.9, damping: 0.6 }),
    cuts: &[Cut::Above(-0.33), Cut::Above(0.33), Cut::All],
    inner: None,
    pivot: [0.01, 0.25, 0.01],
    crumbs: &[],
    crumb_count: (0, 0),
    drops: &[0.45, 0.85, 1.25, 1.6, 1.95, 2.3],
    sounds: ["eat_kelp_slurp", "eat_chew", "eat_swallow", "eat_done"],
    ..BREAD
};

const POP: FoodClip = FoodClip {
    eat_time: 1.6,
    bites: 1,
    raise: 0.34,
    anticipate_secs: 0.07,
    bite_secs: 0.06,
    chew_cycles: (3, 3),
    chew_hz: 7.0,
    swallow_secs: 0.25,
    lower: 0.50,
    mouth: [0.03, -0.14, -0.28, -20.0, 0.0, 0.0, 10.0, 6.0, 4.0],
    raise_mid: [0.01, 0.01, 0.0, 0.0, 0.0, 6.0, 0.0, 0.0, 0.0],
    side: [0.0; 9],
    per_bite: [0.0; 9],
    cuts: &[Cut::All],
    sounds: ["eat_pop", "eat_chew", "eat_swallow", "eat_done"],
    ..BREAD
};

const DRINK: FoodClip = FoodClip {
    eat_time: 3.2,
    bites: 3,
    raise: 0.45,
    anticipate_secs: 0.14,
    bite_secs: 0.16,
    chew_cycles: (1, 1),
    chew_hz: 2.2,
    mouth: [0.02, -0.15, -0.30, -35.0, 0.0, 0.0, 14.0, 4.0, 0.0],
    bite: [0.0, 0.012, 0.016, -20.0, 0.0, 0.0, 4.0, 0.0, 0.0],
    tear: [0.0, 0.0, 0.0, 6.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    side: [0.0; 9],
    per_bite: [0.0, 0.0, 0.0, -2.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    cuts: &[],
    inner: None,
    crumbs: &[],
    crumb_count: (0, 0),
    camera: Feedback { sip_tilt: 2.5, ..FEEDBACK },
    sounds: ["drink_sip", "drink_gulp", "eat_swallow", "eat_done"],
    ..BREAD
};

/// Порядок — `FoodAnimKind::index`.
pub static CLIPS: [FoodClip; 5] = [BREAD, FISH, KELP, POP, DRINK];

/// Цвета пара и капель.
pub const STEAM_COLORS: [[f32; 3]; 2] = [[0.93, 0.93, 0.95], [0.80, 0.82, 0.86]];
pub const DROP_COLORS: [[f32; 3]; 2] = [[0.72, 0.90, 1.0], [0.45, 0.72, 0.98]];
/// Кости рыбы, глаз, палочка.
pub const BONE: [f32; 3] = [1.0, 0.94, 0.76];
pub const BONE_DARK: [f32; 3] = [0.88, 0.78, 0.58];
pub const BONE_EYE: [f32; 3] = [0.12, 0.11, 0.10];
pub const STICK: [f32; 3] = [0.96, 0.72, 0.34];
