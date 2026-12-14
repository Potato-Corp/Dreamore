//! Внешний вид игрока по нику (Part 4, §2.3): цвет, металличность и шероховатость.
//!
//! Ник — зерно. Хеш FNV-1a по байтам ника (UTF-8) с перемешиванием splitmix64: не зависит от
//! платформы и запуска (std `DefaultHasher` для этого не годится), поэтому у всех игроков одинаков.
//! По сети вид не передаётся — каждый считает его сам из ника, который прислал хост.
//!
//! Цвет: оттенок по кругу без зелени травы (80–140°), насыщенность 55–85 %, светлота 58–72 % (HSL) — не тёмный и не
//! серый, чтобы фигура не терялась на траве, песке и в шахте. Металл 0–60 %, шероховатость 20–80 %.
//! Блеск и отражение неба по ним — `BodySheen` (`body_surface.wesl`, Prerelease 4.3 §4).
//!
//! Свой скин (Prerelease 4.3, этап 1): `Skin` — оттенок, яркость и оттенок второго цвета (руки и
//! ноги) из редактора `skin_editor`. Лежит в `skin.txt` папки данных, по сети идёт в `Hello`,
//! `PeerInfo` и `Msg::Skin`. Есть скин — цвета из него, нет — по нику, как раньше. Блеск и
//! шероховатость всегда по нику.

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Оттенок, градусы 0..360.
    pub hue: f32,
    pub saturation: f32,
    pub lightness: f32,
    /// Второй цвет (руки и ноги): оттенок, насыщенность, светлота. Без скина — как основной.
    pub second: [f32; 3],
    /// Металличность, проценты 0..=60.
    pub metallic_pct: u8,
    /// Шероховатость, проценты 20..=80.
    pub roughness_pct: u8,
}

impl Look {
    pub fn color(&self) -> Color {
        Color::hsl(self.hue, self.saturation, self.lightness)
    }

    pub fn color2(&self) -> Color {
        Color::hsl(self.second[0], self.second[1], self.second[2])
    }

    /// С этим скином: цвета из него, блеск и шероховатость прежние.
    pub fn with_skin(mut self, skin: Option<Skin>) -> Look {
        if let Some(s) = skin.map(Skin::clamped) {
            self.hue = s.hue;
            self.saturation = SKIN_SAT;
            self.lightness = s.lightness();
            self.second = [s.hue2, SKIN_SAT, s.lightness() * SECOND_DIM];
        }
        self
    }

    /// Цвет вершины (линейный) для доли второго цвета `k` (0 — основной, 1 — второй). Металлу чуть
    /// светлее: рассеянного света у него меньше (отражение неба — в `body_surface.wesl`).
    pub fn vertex_color(&self, k: f32) -> [f32; 4] {
        let lift = 1.0 + 0.15 * self.metallic();
        let a = self.color().to_linear();
        let b = self.color2().to_linear();
        let mix = |x: f32, y: f32| ((x + (y - x) * k) * lift).min(1.0);
        [mix(a.red, b.red), mix(a.green, b.green), mix(a.blue, b.blue), 1.0]
    }

    pub fn metallic(&self) -> f32 {
        self.metallic_pct as f32 / 100.0
    }

    pub fn roughness(&self) -> f32 {
        self.roughness_pct as f32 / 100.0
    }

    /// Материал тела: цвета — в вершинах сетки (`vertex_color`), основа белая. Блеск и
    /// отражение неба по металличности и шероховатости — `BodySheen`.
    pub fn material(&self) -> BodyMat {
        ExtendedMaterial {
            base: StandardMaterial {
                base_color: Color::WHITE,
                metallic: self.metallic(),
                perceptual_roughness: self.roughness(),
                reflectance: 0.4,
                ..default()
            },
            extension: BodySheen::default(),
        }
    }
}

/// Отражение неба на фигуре (Prerelease 4.3, §4; `body_surface.wesl`): своих параметров нет,
/// металличность и шероховатость берутся из `StandardMaterial`, небо — из тумана камеры.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug, Default)]
pub struct BodySheen {}

impl MaterialExtension for BodySheen {
    fn fragment_shader() -> ShaderRef {
        "shaders/body_surface.wesl".into()
    }
}

/// Материал тела фигуры игрока.
pub type BodyMat = ExtendedMaterial<StandardMaterial, BodySheen>;

/// Свой скин сейчас (`skin.txt`). Меняет окно скина, сеть рассылает смену.
#[derive(Resource, Default, Clone, Copy, PartialEq)]
pub struct MySkin(pub Option<Skin>);

/// Насыщенность цветов скина и насколько второй цвет темнее основного.
const SKIN_SAT: f32 = 0.7;
const SECOND_DIM: f32 = 0.88;

/// Свой скин: оттенок 0..360, яркость 0..1, оттенок второго цвета 0..360.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Skin {
    pub hue: f32,
    pub bright: f32,
    pub hue2: f32,
}

impl Skin {
    /// В пределах, без NaN: скин приходит и из сети.
    pub fn clamped(self) -> Skin {
        let hue = |h: f32| if h.is_finite() { h.rem_euclid(360.0) } else { 0.0 };
        Skin { hue: hue(self.hue), bright: if self.bright.is_finite() { self.bright.clamp(0.0, 1.0) } else { 0.5 }, hue2: hue(self.hue2) }
    }

    /// Светлота HSL: от тёмного 0,22 до светлого 0,82.
    pub fn lightness(&self) -> f32 {
        0.22 + 0.6 * self.bright
    }

    /// Скин, похожий на вид по нику: с него редактор начинает, если своего ещё нет.
    pub fn from_look(l: &Look) -> Skin {
        Skin { hue: l.hue, bright: ((l.lightness - 0.22) / 0.6).clamp(0.0, 1.0), hue2: l.second[0] }
    }
}

/// Свой скин из `skin.txt`. Нет файла или он испорчен — `None` (вид по нику).
pub fn load_skin() -> Option<Skin> {
    let text = std::fs::read_to_string(crate::save::root().join("skin.txt")).ok()?;
    ron::from_str::<Skin>(text.trim()).ok().map(Skin::clamped)
}

pub fn store_skin(skin: Skin) {
    let path = crate::save::root().join("skin.txt");
    match ron::to_string(&skin.clamped()) {
        Ok(text) => {
            if let Err(e) = std::fs::write(&path, text) {
                warn!("skin: не записан {path:?}: {e}");
            }
        }
        Err(e) => warn!("skin: {e}"),
    }
}

/// Своё лицо (`face::FACES` вариантов), файл `face.txt`. Нет файла — 0.
#[derive(Resource, Default, Clone, Copy, PartialEq)]
pub struct MyFace(pub u8);

pub fn load_face() -> u8 {
    std::fs::read_to_string(crate::save::root().join("face.txt")).ok().and_then(|t| t.trim().parse().ok()).map(super::face::clamp).unwrap_or(0)
}

pub fn store_face(face: u8) {
    let path = crate::save::root().join("face.txt");
    if let Err(e) = std::fs::write(&path, face.to_string()) {
        warn!("face: не записан {path:?}: {e}");
    }
}

/// Убрать свой скин: цвета снова по нику.
pub fn clear_skin() {
    let path = crate::save::root().join("skin.txt");
    if path.exists()
        && let Err(e) = std::fs::remove_file(&path)
    {
        warn!("skin: не удалён {path:?}: {e}");
    }
}

/// Хеш ника: FNV-1a 64 + финал splitmix64 (близкие ники расходятся далеко).
pub fn nick_hash(nick: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in nick.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}

/// Оттенки травы (80–140°) пропускаются: зелёная фигура терялась бы на поверхности.
/// `raw` — 0..300, результат — 0..80 и 140..360.
fn skip_grass(raw: f32) -> f32 {
    if raw < 80.0 { raw } else { (raw + 60.0).min(359.99) }
}

/// Вид игрока по нику. Один ник — всегда один вид.
pub fn look_for(nick: &str) -> Look {
    let h = nick_hash(nick);
    let part = |shift: u32, bits: u32| ((h >> shift) & ((1 << bits) - 1)) as f32 / ((1u64 << bits) - 1) as f32;
    let (hue, saturation, lightness) = (skip_grass(part(0, 16) * 300.0), 0.55 + 0.30 * part(16, 8), 0.58 + 0.14 * part(24, 8));
    Look {
        hue,
        saturation,
        lightness,
        second: [hue, saturation, lightness],
        metallic_pct: (part(32, 8) * 60.0).round() as u8,
        roughness_pct: 20 + (part(40, 8) * 60.0).round() as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_nick_same_look() {
        assert_eq!(look_for("Серёжа"), look_for("Серёжа"));
        assert_eq!(look_for("Игрок 2"), look_for("Игрок 2"));
    }

    #[test]
    fn hash_is_fixed() {
        // Значение не должно меняться между версиями: иначе у игроков разных версий разный вид.
        assert_eq!(nick_hash(""), {
            let h: u64 = 0xcbf2_9ce4_8422_2325;
            let h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            let h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            h ^ (h >> 31)
        });
        assert_eq!(look_for("Игрок"), look_for("Игрок"));
        assert_ne!(nick_hash("Игрок"), nick_hash("Игрок 2"));
    }

    #[test]
    fn looks_stay_in_range_and_differ() {
        let nicks: Vec<String> = (0..300).map(|i| format!("player{i}")).collect();
        let looks: Vec<Look> = nicks.iter().map(|n| look_for(n)).collect();
        for l in &looks {
            assert!((0.0..360.0).contains(&l.hue));
            assert!(!(80.0..140.0).contains(&l.hue), "трава {}", l.hue);
            assert!((0.55..=0.85).contains(&l.saturation));
            assert!((0.58..=0.72).contains(&l.lightness));
            assert!(l.metallic_pct <= 60);
            assert!((20..=80).contains(&l.roughness_pct));
            let m = l.material();
            assert!(m.base.metallic <= 0.6 && m.base.perceptual_roughness >= 0.2);
            // Без скина второй цвет совпадает с основным: прежние фигуры не меняются.
            assert_eq!(l.vertex_color(0.0), l.vertex_color(1.0));
        }
        // Оттенки разбросаны по кругу: в каждой части вне травы есть ники.
        for lo in [0.0, 40.0, 140.0, 200.0, 260.0, 320.0] {
            assert!(looks.iter().any(|l| l.hue >= lo && l.hue < lo + 40.0), "сектор {lo}");
        }
        // Соседние ники почти никогда не похожи по оттенку.
        let close = looks.windows(2).filter(|w| {
            let d = (w[0].hue - w[1].hue).abs();
            d.min(360.0 - d) < 10.0
        });
        assert!(close.count() < 30);
    }

    #[test]
    fn colors_are_not_dark() {
        for i in 0..200 {
            let c = look_for(&format!("n{i}")).color().to_srgba();
            let luma = 0.2126 * c.red + 0.7152 * c.green + 0.0722 * c.blue;
            assert!(luma > 0.25, "ник n{i}: яркость {luma}");
        }
    }

    #[test]
    fn skin_overrides_colors_only() {
        let base = look_for("Bob");
        let skin = Skin { hue: 200.0, bright: 1.0, hue2: 20.0 };
        let l = base.with_skin(Some(skin));
        assert_eq!(l.hue, 200.0);
        assert!((l.lightness - 0.82).abs() < 1e-6);
        assert_eq!(l.second[0], 20.0);
        assert_eq!((l.metallic_pct, l.roughness_pct), (base.metallic_pct, base.roughness_pct));
        assert_eq!(base.with_skin(None), base);
        assert_ne!(l.vertex_color(0.0), l.vertex_color(1.0));
    }

    #[test]
    fn bad_skin_is_clamped() {
        let s = Skin { hue: f32::NAN, bright: 7.0, hue2: -30.0 }.clamped();
        assert_eq!(s, Skin { hue: 0.0, bright: 1.0, hue2: 330.0 });
        let back: Skin = ron::from_str(&ron::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        let l = look_for("Ann");
        let round = Skin::from_look(&l);
        assert!((round.lightness() - l.lightness).abs() < 1e-4);
    }
}
