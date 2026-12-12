//! Песня у ящика с нубами (просьба 2026-12-05): подходишь к ящику на крыше главного корпуса —
//! начинает играть, по кругу. Слышно сбоку, сверху и снизу с улицы; внутри корпуса — нет
//! (правки 2026-12-12c, этап E: тише и ближе к ящику).
//! Файл кладёт пользователь: первый mp3/ogg из `assets/music/noobs/`. Нет файла — тишина.

use crate::player::PlayerCamera;
use bevy::audio::{AudioSink, AudioSinkPlayback, PlaybackMode, Volume};
use bevy::prelude::*;

/// Дальше этого (м) от ящика не слышно.
const RANGE: f32 = 13.0;
/// Громкость вплотную.
const LOUD: f32 = 0.4;
/// Снизу высота считается с этим множителем: с земли у корпуса (ящик на ~12 м) тоже слышно.
const BELOW_K: f32 = 0.45;
/// Нарастание и затухание, громкость в секунду.
const FADE: f32 = 1.2;

#[derive(Component)]
pub(super) struct Tacos;

/// Путь к песне (ищется один раз).
fn song() -> Option<String> {
    let dir = crate::assets_dir().join("music").join("noobs");
    let mut list: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let ext = name.rsplit('.').next()?.to_ascii_lowercase();
            (ext == "mp3" || ext == "ogg").then(|| format!("music/noobs/{name}"))
        })
        .collect();
    list.sort();
    list.into_iter().next()
}

/// Насколько громко должно быть в точке `eye` (0 — не слышно).
fn loudness(eye: Vec3, crates: &[Vec3], indoors: bool) -> f32 {
    if indoors {
        return 0.0;
    }
    crates
        .iter()
        .map(|c| {
            let mut d = eye - *c;
            if d.y < 0.0 {
                d.y *= BELOW_K;
            }
            let k = (1.0 - d.length() / RANGE).clamp(0.0, 1.0);
            k * k * LOUD
        })
        .fold(0.0, f32::max)
}

pub(super) fn play(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<AssetServer>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut q: Query<(Entity, Option<&mut AudioSink>), With<Tacos>>,
    mut path: Local<Option<Option<String>>>,
    mut level: Local<f32>,
) {
    let Some(file) = path.get_or_insert_with(song).clone() else { return };
    let Ok(cam) = camera.single() else { return };
    // Ящик: от дна (`NOOB_CRATE`) до верха кучи, звук из середины.
    let floors: Vec<Vec3> = super::noob_crates().into_iter().map(|c| c - Vec3::Y * 0.7).collect();
    let eye = cam.translation();
    let want = if crate::death_system::hushed() { 0.0 } else { loudness(eye, &floors, super::in_hq(eye)) };
    let step = FADE * time.delta_secs();
    *level = if *level < want { (*level + step).min(want) } else { (*level - step).max(want) };
    if q.is_empty() {
        if *level > 0.0 {
            commands.spawn((Tacos, AudioPlayer::new(assets.load::<AudioSource>(file)), PlaybackSettings { mode: PlaybackMode::Loop, volume: Volume::Linear(0.0), ..default() }));
        }
        return;
    }
    for (e, sink) in &mut q {
        if *level <= 0.0 {
            // Отошёл — песня останавливается; вернёшься — начнётся сначала.
            commands.entity(e).despawn();
        } else if let Some(mut sink) = sink {
            sink.set_volume(Volume::Linear(*level));
        }
    }
}

/// Только в меню и паузе не играет.
pub(super) fn stop(mut commands: Commands, q: Query<Entity, With<Tacos>>) {
    for e in &q {
        commands.entity(e).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heard_outside_not_indoors() {
        let c = [Vec3::new(0.0, 12.5, 0.0)];
        assert!(loudness(Vec3::new(5.0, 13.0, 0.0), &c, false) > 0.0, "сбоку");
        assert!(loudness(Vec3::new(0.0, 20.0, 0.0), &c, false) > 0.0, "сверху");
        assert!(loudness(Vec3::new(6.0, 1.7, 0.0), &c, false) > 0.0, "снизу с улицы");
        assert_eq!(loudness(Vec3::new(0.0, 8.0, 0.0), &c, true), 0.0, "в здании");
        assert_eq!(loudness(Vec3::new(20.0, 12.5, 0.0), &c, false), 0.0, "далеко");
        assert!(loudness(Vec3::new(0.5, 12.5, 0.0), &c, false) <= LOUD);
    }

    #[test]
    fn hq_rooms_are_indoors() {
        use crate::structures::hq::indoors;
        assert!(indoors(Vec3::new(0.0, 2.0, 0.0)), "холл");
        assert!(indoors(Vec3::new(4.6, 8.0, -2.5)), "склад в правом блоке");
        assert!(!indoors(crate::structures::hq::NOOB_CRATE + Vec3::Y * 1.7), "крыша у ящика");
        assert!(!indoors(Vec3::new(0.0, 1.7, 12.0)), "улица перед входом");
    }
}
