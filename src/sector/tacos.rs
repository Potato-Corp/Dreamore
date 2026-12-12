//! Песня у ящика с нубами (просьба 2026-12-05): подходишь к ящику на крыше главного корпуса —
//! начинает играть, по кругу. Слышно сбоку и сверху, снизу (из корпуса под крышей) — нет.
//! Файл кладёт пользователь: первый mp3/ogg из `assets/music/noobs/`. Нет файла — тишина.

use crate::player::PlayerCamera;
use bevy::audio::{AudioSink, AudioSinkPlayback, PlaybackMode, Volume};
use bevy::prelude::*;

/// Дальше этого (м) от ящика не слышно.
const RANGE: f32 = 24.0;
/// Громкость вплотную.
const LOUD: f32 = 0.8;
/// Ниже дна ящика больше чем на столько — «снизу», не играет.
const BELOW: f32 = 0.6;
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
fn loudness(eye: Vec3, crates: &[Vec3]) -> f32 {
    crates
        .iter()
        .filter(|c| eye.y >= c.y - BELOW)
        .map(|c| {
            let k = (1.0 - eye.distance(*c) / RANGE).clamp(0.0, 1.0);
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
    let want = loudness(cam.translation(), &floors);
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
    fn heard_from_sides_and_above_not_below() {
        let c = [Vec3::new(0.0, 10.0, 0.0)];
        assert!(loudness(Vec3::new(5.0, 10.5, 0.0), &c) > 0.0, "сбоку");
        assert!(loudness(Vec3::new(0.0, 18.0, 0.0), &c) > 0.0, "сверху");
        assert_eq!(loudness(Vec3::new(0.0, 6.0, 0.0), &c), 0.0, "снизу");
        assert_eq!(loudness(Vec3::new(40.0, 10.0, 0.0), &c), 0.0, "далеко");
    }
}
