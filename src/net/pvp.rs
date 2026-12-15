//! Удары по другим игрокам (Prerelease 4.2, этап 5: `/gamerule friendlyFire`).
//!
//! - Свой удар (`building::breaking::Blow`: инструмент или рука) попал в фигуру другого игрока
//!   (луч камеры против капсулы тела, ближе моба под прицелом) → `PlayerHit`.
//! - Решает хост (`host_hit`): правило `friendlyFire`, не чаще `GAP` с от одного игрока, урон не больше
//!   `MAX`. Ударенному — `Msg::Hurt` (хосту — сразу `hurt`). Ударенный засчитывает урон у себя
//!   (`survival::Damage`, причина `Player`): здоровье живёт у каждого своё. Креатив, наблюдатель и
//!   возрождение урон не принимают, как и любой другой.
//! - Без сети ударить некого: ничего не делает.

use super::{Net, Peers, transport::Server, wire::Msg};
use crate::building::breaking::Blow;
use crate::inventory::Tool;
use crate::player::PlayerCamera;
use crate::survival::{Damage, DamageCause};
use bevy::prelude::*;
use std::collections::HashMap;

/// Свой удар попал в игрока `target`.
#[derive(Message, Clone, Copy, Debug)]
pub struct PlayerHit {
    pub target: u32,
    pub amount: f32,
}

/// Дальность удара, м, и тело: капсула от `LOW` до `HIGH` над ногами радиусом `RADIUS`.
const REACH: f32 = 3.0;
const RADIUS: f32 = 0.42;
const LOW: f32 = 0.25;
const HIGH: f32 = 1.7;
/// Хост: удары одного игрока не чаще, с, и не сильнее (здоровье 100).
const GAP: f64 = 0.25;
const MAX: f32 = 15.0;

/// Урон удара: рука слабее инструмента, меч сильнее всего.
pub fn amount(tool: Option<Tool>) -> f32 {
    match tool {
        None => 4.0,
        Some(Tool::Sword) => 12.0,
        Some(Tool::Axe) => 9.0,
        Some(_) => 7.0,
    }
}

/// Луч `o`+`d`·t (d единичный) против капсулы тела с ногами в `feet`: на каком t попал.
pub fn ray_body(o: Vec3, d: Vec3, feet: Vec3) -> Option<f32> {
    let a = feet + Vec3::Y * LOW;
    let u = Vec3::Y * (HIGH - LOW);
    let w = o - a;
    let (b, c, dd, e) = (d.dot(u), u.dot(u), d.dot(w), u.dot(w));
    let den = c - b * b;
    let s = if den > 1e-6 { ((b * e - c * dd) / den).max(0.0) } else { 0.0 };
    let q = ((o + d * s - a).dot(u) / c).clamp(0.0, 1.0);
    let p = a + u * q;
    let s = (p - o).dot(d).max(0.0);
    let dist = (o + d * s).distance(p);
    (dist <= RADIUS && s <= REACH).then_some(s)
}

pub struct PvpPlugin;

impl Plugin for PvpPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LastHits>()
            .init_resource::<PlayerAim>()
            .init_resource::<LastAttacker>()
            .add_systems(Update, (aim, swing).chain().after(crate::drops::Aiming).run_if(crate::menu::playing));
    }
}

/// Кто ударил меня последним и когда (реальное время): для сообщения о смерти (`deaths`).
#[derive(Resource, Default)]
pub struct LastAttacker(pub Option<(u32, f64)>);

/// Игрок под прицелом ближе `REACH` (и ближе моба): по нему топор рубит своим клипом (`hands`).
#[derive(Resource, Default)]
pub struct PlayerAim(pub Option<u32>);

/// Хост: когда каждый игрок бил последний раз (реальное время).
#[derive(Resource, Default)]
struct LastHits(HashMap<u32, f64>);

fn aim(
    (net, peers, time): (Res<Net>, Res<Peers>, Res<Time<Real>>),
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    mob: Res<crate::critters::CritterAim>,
    (rules, death): (Res<crate::rules::Rules>, Res<crate::death_system::DeathState>),
    mut out: ResMut<PlayerAim>,
) {
    out.0 = None;
    if !net.active() || rules.spectator() || !death.alive() {
        return;
    }
    let Ok(cam) = cam.single() else { return };
    let now = time.elapsed_secs_f64();
    let (o, d) = (cam.translation(), cam.forward().as_vec3());
    let best = peers
        .others()
        .filter_map(|(id, p)| Some((id, ray_body(o, d, Vec3::from(p.pose(now).filter(|q| !q.dead)?.pos))?)))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let Some((target, t)) = best else { return };
    // Моб ближе — удар достался ему.
    if mob.0.is_some_and(|(_, dc)| dc < t) {
        return;
    }
    out.0 = Some(target);
}

fn swing(
    mut blows: MessageReader<Blow>,
    aim: Res<PlayerAim>,
    mut out: MessageWriter<PlayerHit>,
    mut landed: MessageWriter<crate::viewmodel::bridge::StrikeLanded>,
) {
    for b in blows.read() {
        let Some(target) = aim.0 else { continue };
        out.write(PlayerHit { target, amount: amount(b.tool) });
        // Инструмент задел тело: короткая задержка руки и глухой звук.
        if b.tool.is_some() {
            landed.write(crate::viewmodel::bridge::StrikeLanded(crate::viewmodel::viewmodel_anim::Material::Creature));
        }
    }
}

/// Хост: игрок `from` ударил `target`.
pub fn host_hit(world: &mut World, server: &Server, from: u32, target: u32, amount: f32) {
    if from == target || !amount.is_finite() || amount <= 0.0 || !world.resource::<Peers>().list.contains_key(&target) {
        return;
    }
    let ff = world.resource::<crate::save::Slot>().0.as_ref().is_none_or(|m| m.game.friendly_fire);
    if !ff {
        return;
    }
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    let mut last = world.resource_mut::<LastHits>();
    if last.0.get(&from).is_some_and(|t| now - t < GAP) {
        return;
    }
    last.0.insert(from, now);
    let amount = amount.min(MAX);
    if target == world.resource::<Peers>().me.unwrap_or(0) {
        hurt(world, from, amount);
    } else {
        server.send(target, &Msg::Hurt { by: from, amount });
    }
}

/// Меня ударил игрок `by`.
pub fn hurt(world: &mut World, by: u32, amount: f32) {
    if !world.resource::<crate::rules::GameRules>().friendly_fire || !amount.is_finite() {
        return;
    }
    let now = world.resource::<Time<Real>>().elapsed_secs_f64();
    world.resource_mut::<LastAttacker>().0 = Some((by, now));
    world.write_message(Damage { amount: amount.clamp(0.0, MAX), cause: DamageCause::Player });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ray_hits_the_body_only_within_reach() {
        let feet = Vec3::new(0.0, 0.0, -2.0);
        let eye = Vec3::new(0.0, 1.6, 0.0);
        let t = ray_body(eye, Vec3::NEG_Z, feet).expect("в грудь");
        assert!((1.5..=2.0).contains(&t), "{t}");
        // Мимо сбоку, над головой, слишком далеко, за спиной.
        assert!(ray_body(eye, (Vec3::new(1.0, 0.0, -2.0)).normalize(), feet).is_none());
        assert!(ray_body(Vec3::new(0.0, 3.0, 0.0), Vec3::NEG_Z, feet).is_none());
        assert!(ray_body(eye, Vec3::NEG_Z, Vec3::new(0.0, 0.0, -5.0)).is_none());
        assert!(ray_body(eye, Vec3::Z, feet).is_none());
        // Сверху вниз в голову.
        assert!(ray_body(Vec3::new(0.0, 3.0, -1.0), (Vec3::new(0.0, 1.5, -2.0) - Vec3::new(0.0, 3.0, -1.0)).normalize(), feet).is_some());
    }

    #[test]
    fn sword_beats_fist() {
        assert!(amount(Some(Tool::Sword)) > amount(Some(Tool::Pickaxe)) && amount(Some(Tool::Pickaxe)) > amount(None));
        assert!(amount(Some(Tool::Sword)) <= MAX);
    }
}
