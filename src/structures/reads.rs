//! Записи и надписи построек (книга торговца в лодке, знаки на камнях руин): E — прочитать.
//! Текст — `underwater::data::note_text`, окно общее с записками кораблей (`underwater::wrecks::NoteUi`), знаки на плитах рисует `rune_ui`,
//! прочитанное попадает в КПК (`When::Wreck(номер)`) и сохраняется вместе с теми записками.

use crate::drops::{Interact, ray_hit};
use crate::player::PlayerCamera;
use crate::underwater::{Changes, wrecks::NoteUi};
use bevy::prelude::*;

#[derive(Component)]
pub struct Read {
    pub note: u8,
    pub prompt: &'static str,
}

pub fn aim(cam: Query<&GlobalTransform, With<PlayerCamera>>, reads: Query<(Entity, &Read, &GlobalTransform)>, mut interact: ResMut<Interact>) {
    let Ok(cam) = cam.single() else { return };
    for (e, r, tf) in &reads {
        if let Some(d) = ray_hit(cam, tf.translation(), 0.45) {
            interact.offer_at(e, d, r.prompt.into(), tf.translation());
        }
    }
}

/// /read <номер> — открыть записку сразу (для снимков).
pub fn command(mut cmds: MessageReader<crate::chat::ChatCommand>, mut note: ResMut<NoteUi>) {
    for c in cmds.read() {
        if let Some(n) = c.0.trim().strip_prefix("read ").and_then(|n| n.trim().parse().ok()) {
            note.show(n);
        }
    }
}

pub fn act(
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<Interact>,
    reads: Query<&Read>,
    mut changes: ResMut<Changes>,
    mut note: ResMut<NoteUi>,
) {
    if !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    let Some(r) = interact.target.and_then(|t| reads.get(t).ok()) else { return };
    changes.notes.insert(r.note);
    note.show(r.note);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// E по книге: записка открыта, запомнена, а в КПК для неё есть запись.
    #[test]
    fn reading_marks_the_note_and_unlocks_the_pda_entry() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>().init_resource::<Interact>().init_resource::<Changes>().init_resource::<NoteUi>().add_systems(Update, act);
        let e = app.world_mut().spawn(Read { note: 100, prompt: "" }).id();
        app.world_mut().resource_mut::<Interact>().target = Some(e);
        app.update();
        assert!(app.world().resource::<Changes>().notes.is_empty());
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyE);
        app.update();
        let c = app.world().resource::<Changes>();
        assert!(c.notes.contains(&100));
        // Переживает сохранение.
        assert!(Changes::from_lines(&c.to_lines()).notes.contains(&100));
    }
}
