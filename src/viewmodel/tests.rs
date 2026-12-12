//! Проверка ударов по заданию docs/archive/SWING_REDO2.md, раздел 6: геометрия горизонтальных взмахов,
//! нет замаха, нет скачков, рывок (jerk) в пределах, скорость непрерывна на стыках ударов,
//! путь одинаков при 60, 144 и 240 FPS.

use super::clip::{degrees, ClipEvent, Common, FeelMix};
use super::{feel, AnimLibrary, ToolAnim, SWING_TOOLS};
use crate::hands::{to_screen, tool_head};
use crate::inventory::{Item, Tool};
use bevy::prelude::*;

/// Предел рывка головы, м/с³ (вне кадров удара). Самый большой — в первые 50 мс горизонтальных
/// взмахов: без замаха голова за это время вливается из покоя в стартовую позу слева (~0,4 м).
pub const JERK_MAX: f32 = 600_000.0;
/// Рывок при 240 FPS не больше стольких раз рывка при 144: у гладкой кривой он одинаков при любой
/// частоте, а ступенька ускорения даёт рывок ~ скачок/dt, то есть растёт в 240/144 = 1,67 раза.
/// Чистые клипы дают 1,0–1,3; с «живостью» до 1,49 — пружина инструмента на старте взмаха из
/// покоя (её вход, поза кисти, обновляется раз в кадр, а ускорения в эти 50 мс огромные).
pub const JERK_FPS_RATIO: f32 = 1.5;
/// Проверка роста рывка с FPS — только для заметного рывка (у мелкого на краю окна удара
/// отношение шумит).
pub const JERK_STEP_MIN: f32 = 100_000.0;
const FPS: [f32; 3] = [60.0, 144.0, 240.0];

/// Без «живости» (разброс, пружины, перенос веса) — сами клипы.
fn pure(common: &Common) -> Common {
    let mut c = *common;
    c.feel = FeelMix { chain: 0.0, spring: 0.0, impact: 0.0, variation: 0.0, fatigue: 0.0, body: 0.0, camera: 0.0 };
    c.layers.tremor = 0.0;
    c.layers.weight_shift = 0.0;
    c
}

fn swing_clips(anim: &ToolAnim) -> Vec<String> {
    anim.clips.keys().filter(|n| !n.starts_with("inspect")).cloned().collect()
}

/// Голова по кадрам: (время от старта удара, точка в осях камеры, кадр удара). Первый кадр
/// симуляции — уже через dt после старта.
fn head_track(frames: &[feel::Frame], head: Vec3, fps: f32) -> Vec<(f32, Vec3, bool)> {
    frames.iter().enumerate().map(|(i, f)| ((i + 1) as f32 / fps, f.rig.to_camera(head), f.events.contains(&ClipEvent::ImpactFrame))).collect()
}

/// Наклон инструмента в кадре (крен, как его видно с экрана): угол оси рукоять → голова от вертикали, °.
fn screen_roll(p: &super::clip::RigPose, head: Vec3) -> f32 {
    let d = p.arm_rot * p.tool_rot * head.normalize();
    (-d.x).atan2(d.y).to_degrees()
}

#[test]
fn horizontal_swings_geometry() {
    let lib = AnimLibrary::embedded();
    for (item, tool) in [(Item::Axe, Tool::Axe), (Item::Sword, Tool::Sword)] {
        let anim = lib.get(tool).expect("клипы");
        let head = tool_head(item, Some(anim));
        for (name, dir) in [("swing_lr", 1.0f32)] {
            let c = anim.clips.get(name).unwrap_or_else(|| panic!("{item:?}: нет {name}"));
            let strike_end = c.recover.expect("recover");
            let n = 200;
            let poses: Vec<_> = (0..=n).map(|i| (i as f32 / n as f32, anim.pose(name, i as f32 / n as f32))).collect();
            let strike: Vec<_> = poses.iter().filter(|(t, _)| *t <= strike_end).collect();
            let range = |v: Vec<f32>| v.iter().copied().fold(f32::MIN, f32::max) - v.iter().copied().fold(f32::MAX, f32::min);
            let arm = range(strike.iter().map(|(_, p)| degrees(p.arm_rot).0).collect());
            // Крен ToolPivot — поворот инструмента в кисти вокруг рукояти (своя ось к голове):
            // кручение (twist) от кадра к кадру, накопленное. Углы Эйлера тут не годятся: при
            // большом рыскании кисти их «крен» ничего не значит.
            let axis = head.normalize();
            let mut acc = 0.0f32;
            let mut rolls = vec![0.0f32];
            for w in strike.windows(2) {
                let mut d = w[0].1.tool_rot.inverse() * w[1].1.tool_rot;
                if d.w < 0.0 {
                    d = -d; // q и −q — один поворот
                }
                let t = Vec3::new(d.x, d.y, d.z).dot(axis);
                acc += 2.0 * t.atan2(d.w).to_degrees();
                rolls.push(acc);
            }
            let roll = range(rolls);
            let lean = range(strike.iter().map(|(_, p)| screen_roll(p, head)).collect());
            let hs: Vec<Vec2> = strike.iter().map(|(_, p)| to_screen(p.to_camera(head), lib.common.fov)).collect();
            let travel = range(hs.iter().map(|h| h.x.clamp(-1.0, 1.0)).collect());
            println!("{item:?} {name}: плечо {arm:.0}°, крен {roll:.0}°, наклон на экране {lean:.0}°, голова прошла {:.0}% ширины, старт {:?}", travel * 50.0, hs[0]);
            // Пользователь выбрал плечо ~70° (2026-11-22), вместо 100° из задания.
            assert!(arm >= 65.0, "{item:?} {name}: плечо повернулось на {arm:.0}° < 65°");
            // Без докрута после удара (пользователю он казался «веером») крен меньше: ≥ 35°.
            assert!(roll >= 35.0, "{item:?} {name}: крен инструмента {roll:.0}° < 35°");
            assert!(travel >= 1.2, "{item:?} {name}: голова прошла {:.0}% ширины < 60%", travel * 50.0);
            // Старт сбоку (L→R — слева, R→L — справа), голова пересекает центр во время удара.
            assert!(hs[0].x * dir < -0.4, "{item:?} {name}: старт не сбоку: {:?}", hs[0]);
            assert!(hs.windows(2).any(|w| w[0].x * w[1].x <= 0.0), "{item:?} {name}: голова не пересекает центр");
            let imp = c.impact().expect("ImpactFrame");
            let h = to_screen(anim.pose(name, imp).to_camera(head), lib.common.fov);
            assert!(h.x.abs() < 0.2 && h.y.abs() < 0.3, "{item:?} {name}: в кадре удара голова в {h:?}");
        }
    }
}

/// С «живостью» (цепочка, пружина, разброс) голова в кадре удара всё равно у прицела.
#[test]
fn impact_on_crosshair_with_feel() {
    let lib = AnimLibrary::embedded();
    for (item, tool) in [(Item::Axe, Tool::Axe), (Item::Sword, Tool::Sword)] {
        let anim = lib.get(tool).expect("клипы");
        let head = tool_head(item, Some(anim));
        for name in ["swing_lr"] {
            for seed in [1, 2, 3, 4, 5] {
                let frames = feel::simulate_fps(anim, &lib.common, name, seed, 0.0, head, 0, 144.0);
                let f = frames.iter().find(|f| f.events.contains(&ClipEvent::ImpactFrame)).expect("удар");
                let h = to_screen(f.rig.to_camera(head), lib.common.fov);
                println!("{item:?} {name} seed {seed}: голова в кадре удара {h:?}");
                assert!(h.x.abs() < 0.25 && h.y.abs() < 0.3, "{item:?} {name} seed {seed}: в кадре удара голова в {h:?}");
            }
        }
    }
}

/// Нет замаха: уже в первых кадрах голова едет в сторону удара, и ни разу не возвращается
/// назад до кадра удара (никакого отвода перед ударом).
#[test]
fn horizontal_swings_have_no_windup() {
    let lib = AnimLibrary::embedded();
    let common = pure(&lib.common);
    for (item, tool) in [(Item::Axe, Tool::Axe), (Item::Sword, Tool::Sword)] {
        let anim = lib.get(tool).expect("клипы");
        let head = tool_head(item, Some(anim));
        for (name, dir) in [("swing_lr", 1.0f32)] {
            let c = &anim.clips[name];
            let fps = 144.0;
            let frames = feel::simulate_fps(anim, &common, name, 1, 0.0, head, 0, fps);
            // Сама кривая клипа: скорость в начале не ноль.
            let p0 = to_screen(anim.pose(name, 0.0).to_camera(head), lib.common.fov);
            let p1 = to_screen(anim.pose(name, 0.01).to_camera(head), lib.common.fov);
            let v0 = (p1.x - p0.x) * dir / (0.01 * c.duration);
            assert!(v0 > 1.0, "{item:?} {name}: старт без скорости ({v0:.2} экрана/с) — это замах");
            let imp = frames.iter().position(|f| f.events.contains(&ClipEvent::ImpactFrame)).expect("удар");
            let xs: Vec<f32> = frames[..=imp].iter().map(|f| to_screen(f.rig.to_camera(head), lib.common.fov).x * dir).collect();
            // Первые кадры — вливание из покоя в стартовую позу (40–60 мс) — уже с ходом.
            let skip = (c.blend.max(0.05) * fps) as usize;
            for w in xs[skip..].windows(2) {
                assert!(w[1] >= w[0] - 1e-3, "{item:?} {name}: голова идёт назад до удара: {w:?}");
            }
        }
    }
}

/// Все клипы, чистые и с «живостью», при 60/144/240: нет скачка позиции за кадр (смещение кадра не
/// больше чем вдвое соседних), рывок головы ≤ JERK_MAX вне кадров удара.
#[test]
fn clips_have_no_snaps_and_bounded_jerk() {
    let lib = AnimLibrary::embedded();
    let mut worst = (0.0f32, String::new());
    for (item, tool, id) in SWING_TOOLS {
        let anim = lib.get(tool).expect("клипы");
        let head = tool_head(item, Some(anim));
        for name in swing_clips(anim) {
            for (kind, common) in [("pure", pure(&lib.common)), ("feel", lib.common)] {
                let mut by_fps = Vec::new();
                for fps in FPS {
                    let tr = head_track(&feel::simulate_fps(anim, &common, &name, 3, 0.0, head, 0, fps), head, fps);
                    let dt = 1.0 / fps;
                    let d: Vec<f32> = tr.windows(2).map(|w| (w[1].1 - w[0].1).length()).collect();
                    // Вливание из покоя в стартовую позу (40–60 мс, по заданию у взмахов без замаха
                    // старт сразу сбоку): это не скачок, если путь растянут на несколько кадров —
                    // ни один кадр не делает больше 60% пути вливания (при 60 FPS это 3–4 кадра, средний — ~48%).
                    let blend_n = ((anim.clips[&name].blend * fps).ceil() as usize + 1).min(d.len());
                    let total: f32 = d[..blend_n].iter().sum();
                    for (i, x) in d[..blend_n].iter().enumerate() {
                        // Скачок — только если кадр и выделяется из соседей, и делает большую часть пути.
                        let near = d[i.saturating_sub(1)].max(d[(i + 1).min(d.len() - 1)]);
                        assert!(*x <= 0.6 * total + 0.002 || *x <= 2.0 * near + 0.002, "{id} {name} {kind} {fps}: вливание — кадр {i} делает {:.0}% пути", x / total * 100.0);
                    }
                    for i in blend_n.max(1)..d.len().saturating_sub(1) {
                        let near = d[i - 1].max(d[i + 1]);
                        assert!(d[i] <= 2.0 * near + 0.002, "{id} {name} {kind} {fps}: скачок в кадре {i}: {:.4} м при соседях {near:.4}", d[i]);
                    }
                    // Рывок: третья разность позиции. У кадра удара (±40 мс) резкое торможение допустимо.
                    let impact_t: Vec<f32> = tr.iter().filter(|p| p.2).map(|p| p.0).collect();
                    let mut top = (0.0f32, 0.0f32);
                    for i in 3..tr.len() {
                        let j = (tr[i].1 - 3.0 * tr[i - 1].1 + 3.0 * tr[i - 2].1 - tr[i - 3].1).length() / (dt * dt * dt);
                        if impact_t.iter().any(|t| (tr[i].0 - t).abs() < 0.04) {
                            continue;
                        }
                        if j > top.0 {
                            top = (j, tr[i].0);
                        }
                        if j > worst.0 {
                            worst = (j, format!("{id} {name} {kind} {fps} t={:.3}", tr[i].0));
                        }
                    }
                    by_fps.push(top);
                }
                let ratio = by_fps[2].0 / by_fps[1].0.max(1.0);
                assert!(
                    ratio <= JERK_FPS_RATIO || by_fps[2].0 < JERK_STEP_MIN,
                    "{id} {name} {kind}: рывок при 240 FPS в {ratio:.2} раза больше, чем при 144 — ступенька ускорения ({by_fps:?})"
                );
            }
        }
    }
    println!("наибольший рывок {:.0} м/с³ — {}", worst.0, worst.1);
    assert!(worst.0 <= JERK_MAX, "рывок {:.0} > {JERK_MAX}: {}", worst.0, worst.1);
}

/// Точка пути в момент `t` (линейно между кадрами).
fn at_time(tr: &[(f32, Vec3, bool)], t: f32) -> Vec3 {
    let i = tr.iter().position(|p| p.0 >= t).unwrap_or(tr.len() - 1);
    if i == 0 {
        return tr[0].1;
    }
    let (a, b) = (&tr[i - 1], &tr[i]);
    a.1.lerp(b.1, ((t - a.0) / (b.0 - a.0).max(1e-6)).clamp(0.0, 1.0))
}

/// Расстояние от точки до ломаной.
fn to_polyline(p: Vec3, line: &[(f32, Vec3, bool)]) -> f32 {
    line.windows(2)
        .map(|w| {
            let (a, b) = (w[0].1, w[1].1);
            let ab = b - a;
            let k = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
            (a + ab * k - p).length()
        })
        .fold(f32::MAX, f32::min)
}

/// Путь одинаков при 60, 144 и 240 FPS (с «живостью» тоже: тот же разброс по seed): форма пути —
/// не дальше 3 см + 20% хода головы за этот кадр от пути при 240 FPS (при 60 FPS голова на ударе проходит до 0,3 м за кадр, и где именно лёг кадр, глазом не видно), а по времени — не больше полкадра при 60 FPS (цели слоёв
/// обновляются раз в кадр, это и есть задержка).
#[test]
fn same_path_at_any_fps() {
    let lib = AnimLibrary::embedded();
    for (item, tool, id) in SWING_TOOLS {
        let anim = lib.get(tool).expect("клипы");
        let head = tool_head(item, Some(anim));
        for name in swing_clips(anim) {
            for (kind, common) in [("pure", pure(&lib.common)), ("feel", lib.common)] {
                let fine = head_track(&feel::simulate_fps(anim, &common, &name, 5, 0.0, head, 0, 240.0), head, 240.0);
                for fps in [60.0, 144.0] {
                    let tr = head_track(&feel::simulate_fps(anim, &common, &name, 5, 0.0, head, 0, fps), head, fps);
                    let (mut shape, mut late) = (0.0f32, 0.0f32);
                    for w in tr.windows(2) {
                        let (t, p) = (w[1].0, w[1].1);
                        let step = (w[1].1 - w[0].1).length();
                        shape = shape.max(to_polyline(p, &fine) - 0.2 * step);
                        let speed = step * fps;
                        let off = (at_time(&fine, t) - p).length();
                        late = late.max(off - 0.5 / 60.0 * speed);
                    }
                    // Чистые клипы — строго. С «живостью» шире: пружина инструмента получает новую цель раз
                    // в кадр, и её перелёт на резкой остановке (молот, кирка) при 60 FPS чуть другой.
                    let tol = if kind == "pure" { 0.015 } else { 0.05 };
                    assert!(shape < tol, "{id} {name} {kind}: при {fps} FPS путь отходит от 240 FPS на {:.1} см сверх допуска", shape * 100.0);
                    assert!(late < tol, "{id} {name} {kind}: при {fps} FPS отстаёт больше полкадра (+{:.1} см)", late * 100.0);
                }
            }
        }
    }
}

/// Удары подряд (очередь): скорость головы непрерывна в кадрах, где начинается следующий удар.
/// Разрыв скорости даёт одинаковый скачок при любой частоте кадров, а у гладкого движения
/// изменение скорости за кадр уменьшается вместе с dt — сравниваем 144 и 240 FPS.
#[test]
fn chained_swings_keep_velocity() {
    let lib = AnimLibrary::embedded();
    let chains: [(Item, Tool, &[&str]); 5] = [
        (Item::Axe, Tool::Axe, &["swing_lr", "swing_lr", "swing_lr"]),
        (Item::Sword, Tool::Sword, &["swing_lr", "swing_lr", "swing_lr"]),
        (Item::Scythe, Tool::Scythe, &["sweep_lr", "flick", "sweep_lr"]),
        (Item::Pickaxe, Tool::Pickaxe, &["overhead", "thrust", "overhead"]),
        (Item::Hammer, Tool::Hammer, &["overhead", "overhead"]),
    ];
    for (item, tool, clips) in chains {
        let anim = lib.get(tool).expect("клипы");
        let head = tool_head(item, Some(anim));
        for kind in ["pure", "feel"] {
            let common = if kind == "pure" { pure(&lib.common) } else { lib.common };
            // Для каждого старта удара — наибольшее изменение скорости за кадр рядом с ним.
            let jumps = |fps: f32| -> Vec<f32> {
                let dt = 1.0 / fps;
                let frames = feel::simulate_chain(anim, &common, clips, 9, head, fps);
                let tr = head_track(&frames, head, fps);
                let v: Vec<Vec3> = tr.windows(2).map(|w| (w[1].1 - w[0].1) / dt).collect();
                frames
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| f.events.contains(&ClipEvent::SwingStart))
                    .map(|(i, _)| (i.saturating_sub(2)..(i + 2).min(v.len() - 1)).map(|k| (v[k + 1] - v[k]).length()).fold(0.0, f32::max))
                    .collect()
            };
            let (a, b) = (jumps(144.0), jumps(240.0));
            assert_eq!(a.len(), clips.len(), "{tool:?}: не все удары начались");
            for (n, (x, y)) in a.iter().zip(&b).enumerate() {
                assert!(*y <= 0.8 * x + 0.3, "{tool:?} {kind}: удар {n} ({}) — скачок скорости на старте {y:.2} м/с при 240 FPS и {x:.2} при 144", clips[n]);
            }
        }
    }
}

/// Отладка: печать кадров головы (DBG_TOOL, DBG_CLIP, DBG_FPS, DBG_PURE, DBG_CHAIN=через запятую).
#[test]
#[ignore]
fn debug_track() {
    let lib = AnimLibrary::embedded();
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.into());
    let id = env("DBG_TOOL", "axe");
    let (item, tool, _) = SWING_TOOLS.into_iter().find(|t| t.2 == id).expect("инструмент");
    let anim = lib.get(tool).expect("клипы");
    let head = tool_head(item, Some(anim));
    let fps: f32 = env("DBG_FPS", "60").parse().expect("fps");
    let common = if env("DBG_PURE", "0") == "1" { pure(&lib.common) } else { lib.common };
    let chain = env("DBG_CHAIN", "");
    let frames = if chain.is_empty() {
        feel::simulate_fps(anim, &common, &env("DBG_CLIP", "swing_lr"), 3, 0.0, head, 0, fps)
    } else {
        feel::simulate_chain(anim, &common, &chain.split(',').collect::<Vec<_>>(), 9, head, fps)
    };
    let tr = head_track(&frames, head, fps);
    let dt = 1.0 / fps;
    for i in 1..tr.len() {
        let s = to_screen(tr[i].1, lib.common.fov);
        let j = if i >= 3 { (tr[i].1 - 3.0 * tr[i - 1].1 + 3.0 * tr[i - 2].1 - tr[i - 3].1).length() / (dt * dt * dt) } else { 0.0 };
        println!("{:4} t={:.4} d={:.4} j={:7.0}k scr=({:+.2},{:+.2}) {}", i, tr[i].0, (tr[i].1 - tr[i - 1].1).length(), j / 1e3, s.x, s.y, if tr[i].2 { "IMPACT" } else { "" });
    }
}

/// Отладка: рывок и расхождение по FPS отдельно для чистых клипов и с «живостью».
#[test]
#[ignore]
fn debug_report() {
    let lib = AnimLibrary::embedded();
    for (item, tool, id) in SWING_TOOLS {
        let anim = lib.get(tool).expect("клипы");
        let head = tool_head(item, Some(anim));
        for name in swing_clips(anim) {
            let mut line = format!("{id:8} {name:14}");
            for (kind, common) in [("pure", pure(&lib.common)), ("feel", lib.common)] {
                let base = head_track(&feel::simulate_fps(anim, &common, &name, 5, 0.0, head, 0, 60.0), head, 60.0);
                let mut jw = Vec::new();
                for fps in FPS {
                    let tr = head_track(&feel::simulate_fps(anim, &common, &name, 5, 0.0, head, 0, fps), head, fps);
                    let dt = 1.0 / fps;
                    let imp: Vec<f32> = tr.iter().filter(|p| p.2).map(|p| p.0).collect();
                    let mut w = (0.0f32, 0.0f32);
                    for i in 3..tr.len() {
                        if imp.iter().any(|t| (tr[i].0 - t).abs() < 0.04) {
                            continue;
                        }
                        let j = (tr[i].1 - 3.0 * tr[i - 1].1 + 3.0 * tr[i - 2].1 - tr[i - 3].1).length() / (dt * dt * dt);
                        if j > w.0 {
                            w = (j, tr[i].0);
                        }
                    }
                    let mut dev = 0.0f32;
                    for (t, p, _) in &base {
                        let i = ((t * fps).round() as usize).saturating_sub(1).min(tr.len() - 1);
                        dev = dev.max((tr[i].1 - *p).length());
                    }
                    jw.push(format!("{:.0}k@{:.2} {:.1}см", w.0 / 1000.0, w.1, dev * 100.0));
                }
                line += &format!(" | {kind}: {}", jw.join(", "));
            }
            println!("{line}");
        }
    }
}

/// Отладка: какой слой «живости» даёт ступеньку рывка (DBG_TOOL, DBG_CLIP).
#[test]
#[ignore]
fn debug_layers() {
    let lib = AnimLibrary::embedded();
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.into());
    let id = env("DBG_TOOL", "axe");
    let name = env("DBG_CLIP", "chop_stab");
    let (item, tool, _) = SWING_TOOLS.into_iter().find(|t| t.2 == id).expect("инструмент");
    let anim = lib.get(tool).expect("клипы");
    let head = tool_head(item, Some(anim));
    let jerk = |common: &Common, fps: f32| {
        let tr = head_track(&feel::simulate_fps(anim, common, &name, 3, 0.0, head, 0, fps), head, fps);
        let dt = 1.0 / fps;
        let mut w = (0.0f32, 0.0f32);
        for i in 3..tr.len() {
            let j = (tr[i].1 - 3.0 * tr[i - 1].1 + 3.0 * tr[i - 2].1 - tr[i - 3].1).length() / (dt * dt * dt);
            if j > w.0 {
                w = (j, tr[i].0);
            }
        }
        w
    };
    let full = lib.common;
    let mut cases: Vec<(&str, Common)> = vec![("full", full), ("pure", pure(&full))];
    for k in ["chain", "spring", "impact", "variation", "fatigue", "body", "camera", "tremor", "shift"] {
        let mut c = full;
        match k {
            "chain" => c.feel.chain = 0.0,
            "spring" => c.feel.spring = 0.0,
            "impact" => c.feel.impact = 0.0,
            "variation" => c.feel.variation = 0.0,
            "fatigue" => c.feel.fatigue = 0.0,
            "body" => c.feel.body = 0.0,
            "camera" => c.feel.camera = 0.0,
            "tremor" => c.layers.tremor = 0.0,
            _ => c.layers.weight_shift = 0.0,
        }
        cases.push((k, c));
    }
    let late = |common: &Common| {
        let fine = head_track(&feel::simulate_fps(anim, common, &name, 5, 0.0, head, 0, 240.0), head, 240.0);
        let tr = head_track(&feel::simulate_fps(anim, common, &name, 5, 0.0, head, 0, 60.0), head, 60.0);
        tr.windows(2).map(|w| ((at_time(&fine, w[1].0) - w[1].1).length() - 0.5 / 60.0 * (w[1].1 - w[0].1).length() * 60.0, w[1].0)).fold((0.0f32, 0.0f32), |m, x| if x.0 > m.0 { x } else { m })
    };
    for (k, c) in cases {
        let l = late(&c);
        println!("без {k:10}: отставание при 60 FPS +{:.1} см @{:.3}", l.0 * 100.0, l.1);
        let (a, b) = (jerk(&c, 144.0), jerk(&c, 240.0));
        println!("без {k:10}: 144 {:.0}k@{:.3}  240 {:.0}k@{:.3}  ×{:.2}", a.0 / 1e3, a.1, b.0 / 1e3, b.1, b.0 / a.0);
    }
}
