//! Внешний вид игрока по нику (Part 4, §2.3): цвет, металличность и шероховатость.
//!
//! Ник — зерно. Хеш FNV-1a по байтам ника (UTF-8) с перемешиванием splitmix64: не зависит от
//! платформы и запуска (std `DefaultHasher` для этого не годится), поэтому у всех игроков одинаков.
//! По сети вид не передаётся — каждый считает его сам из ника, который прислал хост.
//!
//! Цвет: оттенок по кругу без зелени травы (80–140°), насыщенность 55–85 %, светлота 58–72 % (HSL) — не тёмный и не
//! серый, чтобы фигура не терялась на траве, песке и в шахте. Металл 0–60 % (окружающей карты
//! отражений нет, сильный металл стал бы почти чёрным), шероховатость 20–80 %.

use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Оттенок, градусы 0..360.
    pub hue: f32,
    pub saturation: f32,
    pub lightness: f32,
    /// Металличность, проценты 0..=60.
    pub metallic_pct: u8,
    /// Шероховатость, проценты 20..=80.
    pub roughness_pct: u8,
}

impl Look {
    pub fn color(&self) -> Color {
        Color::hsl(self.hue, self.saturation, self.lightness)
    }

    pub fn metallic(&self) -> f32 {
        self.metallic_pct as f32 / 100.0
    }

    pub fn roughness(&self) -> f32 {
        self.roughness_pct as f32 / 100.0
    }

    /// Материал тела. Металлу чуть светлее основа: без карты отражений он темнеет.
    pub fn material(&self) -> StandardMaterial {
        let lift = 1.0 + 0.35 * self.metallic();
        let c = self.color().to_srgba();
        StandardMaterial {
            base_color: Color::srgb((c.red * lift).min(1.0), (c.green * lift).min(1.0), (c.blue * lift).min(1.0)),
            metallic: self.metallic(),
            perceptual_roughness: self.roughness(),
            reflectance: 0.4,
            ..default()
        }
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
    Look {
        hue: skip_grass(part(0, 16) * 300.0),
        saturation: 0.55 + 0.30 * part(16, 8),
        lightness: 0.58 + 0.14 * part(24, 8),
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
            assert!(m.metallic <= 0.6 && m.perceptual_roughness >= 0.2);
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
}
