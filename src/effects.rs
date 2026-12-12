//! Эффекты на игроке (EffectsPlugin): только от бустов и внешних воздействий, со сроком.
//! Шкалы (голод, жажда, кислород, стамина) эффектами не считаются. Список показывает серый
//! лейбл HUD по клавише L (`hud::EFFECTS_KEY`).
//!
//! Пока единственный эффект — тошнота от серных рек (Серные Пещеры, docs/archive/AMBER_SULFUR.md,
//! `src/camp/sulfur.rs`): экран плавно качается и кренится (`nausea_sway`), сила нарастает
//! за пару секунд и спадает в последние 3 секунды. Настройка тряски камеры гасит и качку.
//! Вручную: `/effect give @s nausea 30`, снять — `/effect clear @s [nausea]`. Бусты торгового
//! автомата (speed, luck, haste) живут в `shop::Market`, но /effect выдаёт и снимает их тоже.
//! Кружки с иконками под миникартой (`hud::effect_circles`) показывают и эффекты, и бусты.
//! Повторное наложение того же эффекта продлевает срок до большего.

use bevy::prelude::*;

/// Имена для /effect: тошнота и три буста автомата.
pub const EFFECT_IDS: &[&str] = &["nausea", "speed", "luck", "haste"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectKind {
    Nausea,
}

impl EffectKind {
    pub fn name(self) -> &'static str {
        match self {
            EffectKind::Nausea => "Тошнота",
        }
    }

    pub fn what(self) -> &'static str {
        match self {
            EffectKind::Nausea => "серные испарения",
        }
    }

    fn parse(id: &str) -> Option<EffectKind> {
        match id {
            "nausea" => Some(EffectKind::Nausea),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effect {
    pub kind: EffectKind,
    /// Осталось, с.
    pub secs: f32,
}

/// Действующие эффекты.
#[derive(Resource, Default, Debug)]
pub struct ActiveEffects(pub Vec<Effect>);

impl ActiveEffects {
    /// Наложить эффект: если уже есть — срок до большего из двух.
    pub fn add(&mut self, kind: EffectKind, secs: f32) {
        match self.0.iter_mut().find(|e| e.kind == kind) {
            Some(e) => e.secs = e.secs.max(secs),
            None => self.0.push(Effect { kind, secs }),
        }
    }

    fn tick(&mut self, dt: f32) {
        for e in &mut self.0 {
            e.secs -= dt;
        }
        self.0.retain(|e| e.secs > 0.0);
    }
}

pub struct EffectsPlugin;

impl Plugin for EffectsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ActiveEffects>()
            .add_systems(Update, (commands_in, tick).chain())
            .add_systems(Update, nausea_sway.after(crate::death_system::CameraOffsets));
    }
}

fn tick(time: Res<Time>, dead: Res<crate::death_system::DeathState>, mut fx: ResMut<ActiveEffects>) {
    if fx.0.is_empty() {
        return;
    }
    // Смерть снимает все эффекты.
    if !dead.alive() {
        fx.0.clear();
        return;
    }
    fx.tick(time.delta_secs());
}

/// Качка от тошноты: медленный крен и покачивание взгляда поверх камеры игрока
/// (`camera_feel` каждый кадр пишет камеру заново, так что добавка не копится).
pub fn nausea_sway(
    time: Res<Time>,
    fx: Res<ActiveEffects>,
    shake: Res<crate::camera_shake::CameraShake>,
    mut k: Local<f32>,
    mut cam: Query<&mut Transform, With<crate::player::PlayerCamera>>,
) {
    let target = fx.0.iter().find(|e| e.kind == EffectKind::Nausea).map_or(0.0, |e| (e.secs / 3.0).min(1.0));
    let dt = time.delta_secs().min(0.1);
    *k += (target - *k) * (1.0 - (-1.5 * dt).exp());
    let a = *k * shake.scale.clamp(0.0, 1.0);
    if a < 1e-3 {
        return;
    }
    let t = time.elapsed_secs();
    let roll = ((t * 0.9).sin() * 0.22 + (t * 1.7 + 1.0).sin() * 0.07) * a;
    let yaw = (t * 0.55 + 2.0).sin() * 0.08 * a;
    let pitch = ((t * 0.75).sin() * 0.06 + (t * 1.3).cos() * 0.025) * a;
    for mut tf in &mut cam {
        tf.rotation *= Quat::from_euler(EulerRot::YXZ, yaw, pitch, roll);
    }
}

/// /effect give <кто> <id> [сек], /effect clear <кто> [id]. Ответ — в чат.
fn commands_in(
    time: Res<Time>,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut fx: ResMut<ActiveEffects>,
    mut market: ResMut<crate::shop::Market>,
    mut chat: ResMut<crate::chat::ChatState>,
) {
    use crate::commands::EffectCmd;
    use crate::shop::Boost;
    let boost = |id: &str| Boost::ALL.into_iter().find(|b| b.id() == id);
    for crate::chat::ChatCommand(c) in cmds.read() {
        let parts: Vec<&str> = c.split_whitespace().collect();
        let Some((&"effect", args)) = parts.split_first() else { continue };
        let reply = match crate::commands::effect(args) {
            Ok(EffectCmd::Give(id, secs)) => {
                match (EffectKind::parse(id), boost(id)) {
                    (Some(kind), _) => fx.add(kind, secs),
                    (None, Some(b)) => market.boosts[b as usize] = market.boosts[b as usize].max(secs),
                    _ => {}
                }
                format!("Эффект {id} на {secs:.0} с")
            }
            Ok(EffectCmd::Clear(None)) => {
                fx.0.clear();
                market.boosts = [0.0; 3];
                "Все эффекты сняты".to_string()
            }
            Ok(EffectCmd::Clear(Some(id))) => {
                if let Some(kind) = EffectKind::parse(id) {
                    fx.0.retain(|e| e.kind != kind);
                }
                if let Some(b) = boost(id) {
                    market.boosts[b as usize] = 0.0;
                }
                format!("Эффект {id} снят")
            }
            Err(e) => e,
        };
        chat.reply(reply, time.elapsed_secs());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_extends_and_expires() {
        let mut fx = ActiveEffects::default();
        fx.add(EffectKind::Nausea, 5.0);
        fx.add(EffectKind::Nausea, 3.0);
        assert_eq!(fx.0.len(), 1);
        assert_eq!(fx.0[0].secs, 5.0);
        fx.tick(4.0);
        assert_eq!(fx.0.len(), 1);
        fx.tick(1.5);
        assert!(fx.0.is_empty());
    }
}
