//! Чем что ломается: удары по блокам, трещины, выпадение.

use super::blocks::Stuff;
use super::grid::{self, RayHit};
use super::{BuildSound, shapes};
use crate::hands::Strike;
use crate::inventory::{Gain, Inventory, InventoryUi, Item, Tool, ToolUsed};
use crate::mining::debris::{Burst, DebrisAssets, Rng};
use crate::mining::marks::{self, MarkAssets, Scar};
use crate::mining::{Hit, REACH, trace};
use crate::nature::{Body, Solid};
use crate::player::{MouseCaptured, PlayerCamera, ViewKick};
use crate::viewmodel::viewmodel_anim::Material as Feel;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// Удар пустой рукой раз в столько секунд.
const PUNCH_SECS: f32 = 0.35;
/// Недобитый блок забывает удары через столько секунд.
const HEAL_SECS: f32 = 20.0;
/// С такой скорости удар тупит инструмент.
const WEAR_FROM: f32 = 0.35;

/// Множитель скорости: нужный инструмент 1, прочие медленнее, рука — медленнее всех.
pub fn affinity(stuff: Stuff, tool: Option<Tool>) -> f32 {
    let pick = matches!(tool, Some(Tool::Pickaxe | Tool::Hammer));
    let axe = tool == Some(Tool::Axe);
    let scythe = tool == Some(Tool::Scythe);
    match (stuff, tool) {
        (Stuff::Stone, None) => 0.1,
        (Stuff::Stone, _) if pick => 1.0,
        (Stuff::Stone, _) => 0.2,
        (Stuff::Wood, None) => 0.15,
        (Stuff::Wood, _) if axe => 1.0,
        (Stuff::Wood, _) if pick => 0.35,
        (Stuff::Wood, _) => 0.25,
        (Stuff::Hay, None) => 0.2,
        (Stuff::Hay, _) if scythe => 1.0,
        (Stuff::Hay, _) if axe => 0.4,
        (Stuff::Hay, _) => 0.3,
        (Stuff::Glass, None) => 0.8,
        (Stuff::Glass, _) => 1.0,
    }
}

/// Что чувствует рука.
fn feel(stuff: Stuff) -> Feel {
    match stuff {
        Stuff::Stone | Stuff::Glass => Feel::Rock,
        Stuff::Wood => Feel::Wood,
        Stuff::Hay => Feel::Grass,
    }
}

/// Можно ли вообще сломать блок: меторий — в креативе чем угодно, в выживании только шестом отладки.
pub fn breakable(block: super::blocks::Block, creative: bool, held: Option<Item>) -> bool {
    block != super::blocks::Block::Meteor || creative || held == Some(Item::DebugStick)
}

/// Креатив: пустая рука бьёт и то, что обычно берёт только инструмент, — деревья, камни, станции,
/// вещи построек, стога и породу в шахте. Землю на поверхности не копает.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn creative_hand(
    mut blows: MessageReader<Blow>,
    rules: Res<crate::rules::Rules>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    solids: Solids,
    blockers: Res<crate::craft::Blockers>,
    props: Query<(Entity, &crate::structures::props::Prop, &Transform)>,
    hay: Query<&Transform, With<crate::camp::Haystack>>,
    mut strikes: MessageWriter<Strike>,
) {
    let hand = blows.read().any(|b| b.tool.is_none());
    let Ok(cam) = camera.single() else { return };
    if !hand || !rules.creative() || front(cam, &solids, &blockers).is_some() {
        return;
    }
    let (o, dir) = (cam.translation(), cam.forward().as_vec3());
    let near: Vec<(Entity, Transform, Body)> =
        solids.iter().filter(|(_, s, tf)| tf.translation.distance(o) < REACH + s.body.reach()).map(|(e, s, tf)| (e, *tf, s.body)).collect();
    let hit = trace(o, dir, &near);
    let t = match hit {
        Some(Hit::Solid(_, q) | Hit::Ground(q)) => q.distance(o),
        None => REACH,
    };
    let tool = if blockers.ray(o, dir, REACH).is_some_and(|s| s < t) || crate::structures::props::aimed(cam, props.iter()).is_some_and(|p| p.1 < t + 0.3) {
        Some(Tool::Axe)
    } else if hay.iter().any(|tf| crate::camp::hay_hit(cam, tf)) {
        Some(Tool::Scythe)
    } else {
        match hit {
            Some(Hit::Solid(e, _)) => solids.get(e).ok().map(|(_, s, _)| if s.kind == crate::nature::Kind::Rock { Tool::Pickaxe } else { Tool::Axe }),
            Some(Hit::Ground(q)) if q.y < crate::camp::mine::MINE_TOP => Some(Tool::Pickaxe),
            _ => None,
        }
    };
    if let Some(tool) = tool {
        strikes.write(Strike { tool });
    }
}

struct Wound {
    hp: f32,
    last: f32,
    /// Держит трещины, пропадает вместе с раной.
    anchor: Entity,
}

/// Недобитые части: клетка и младший октант части.
#[derive(Resource, Default)]
struct Wounds(HashMap<(IVec3, u32), Wound>);

/// Удар по блоку: инструментом или рукой (`None`).
#[derive(Message, Clone, Copy)]
pub struct Blow {
    pub tool: Option<Tool>,
}

pub fn plugin(app: &mut App) {
    app.init_resource::<Wounds>().add_message::<Blow>().add_systems(
        Update,
        (
            aim.after(crate::craft::station_aim),
            (tools, punch.run_if(crate::menu::playing), blows).chain().after(aim),
            creative_hand.after(blows),
            heal,
            super::wall_for_interact.before(crate::drops::Aiming),
        ),
    );
}

pub fn reset(world: &mut World) {
    let old: Vec<Entity> = world.resource_mut::<Wounds>().0.drain().map(|w| w.1.anchor).collect();
    for e in old {
        if let Ok(e) = world.get_entity_mut(e) {
            e.despawn();
        }
    }
}

type Solids<'w, 's> = Query<'w, 's, (Entity, &'static Solid, &'static Transform)>;

/// Блок под прицелом, если перед ним нет камня, пальмы, земли или станции.
fn front(cam: &GlobalTransform, solids: &Solids, blockers: &crate::craft::Blockers) -> Option<RayHit> {
    let (o, dir) = (cam.translation(), cam.forward().as_vec3());
    let hit = grid::ray(o, dir, REACH)?;
    if blockers.ray(o, dir, REACH).is_some_and(|t| t < hit.t) {
        return None;
    }
    let near: Vec<(Entity, Transform, Body)> = solids
        .iter()
        .filter(|(_, s, tf)| tf.translation.distance(o) < REACH + s.body.reach())
        .map(|(e, s, tf)| (e, *tf, s.body))
        .collect();
    match trace(o, dir, &near) {
        Some(Hit::Solid(_, q) | Hit::Ground(q)) if hit.t >= q.distance(o) + super::BEHIND => None,
        _ => Some(hit),
    }
}

/// Рука знает, по чему бьёт (выбор удара и хитстоп).
fn aim(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    solids: Solids,
    blockers: Res<crate::craft::Blockers>,
    mut target: ResMut<crate::hands::AimTarget>,
    mut aim_hit: ResMut<crate::viewmodel::AimHit>,
) {
    use crate::viewmodel::{AimHit, TargetKind as T};
    let Ok(cam) = camera.single() else { return };
    let Some(hit) = front(cam, &solids, &blockers) else { return };
    let (kind, t) = match hit.part.block.stuff() {
        Stuff::Wood => (Some(crate::nature::Kind::Palm), T::Tree),
        Stuff::Hay => (Some(crate::nature::Kind::Bush), T::Bush),
        _ => (Some(crate::nature::Kind::Rock), T::Rock),
    };
    if target.0 != kind {
        target.0 = kind;
    }
    *aim_hit = AimHit { kind: t, point: Some(hit.point), normal: Some(hit.normal) };
}

fn tools(mut strikes: MessageReader<Strike>, mut out: MessageWriter<Blow>) {
    for s in strikes.read() {
        if !matches!(s.tool, Tool::Rod | Tool::Basket | Tool::Staff) {
            out.write(Blow { tool: Some(s.tool) });
        }
    }
}

/// Пустая рука, блок или ресурс: зажатая ЛКМ бьёт по блоку.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn punch(
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    (captured, ui, chat): (Res<MouseCaptured>, Res<InventoryUi>, Res<crate::chat::ChatState>),
    inv: Res<Inventory>,
    vitals: Res<crate::hud::Vitals>,
    rules: Res<crate::rules::Rules>,
    mut wait: Local<f32>,
    curve: Res<super::placement::CurveTool>,
    mut push: ResMut<crate::hands::UsePush>,
    mut out: MessageWriter<Blow>,
) {
    *wait -= time.delta_secs();
    let free = inv.held().is_none_or(|i| i.tool().is_none() && !i.station());
    // ЛКМ, который отменил первую точку гнутого стекла, никого не бьёт.
    if curve.busy() || !free || *wait > 0.0 || !mouse.pressed(MouseButton::Left) || !captured.0 || ui.open || chat.open || vitals.health <= 0.0 || rules.spectator() {
        return;
    }
    *wait = PUNCH_SECS;
    push.0 = true;
    out.write(Blow { tool: None });
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn blows(
    mut commands: Commands,
    time: Res<Time>,
    mut blows: MessageReader<Blow>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    solids: Solids,
    blockers: Res<crate::craft::Blockers>,
    inv: Res<Inventory>,
    mut wounds: ResMut<Wounds>,
    mut scars: Query<(Entity, &mut Scar, &mut MeshMaterial3d<StandardMaterial>)>,
    (mut mark_assets, mut meshes, mut debris, mut materials, mut kick): (
        ResMut<MarkAssets>,
        ResMut<Assets<Mesh>>,
        ResMut<DebrisAssets>,
        ResMut<Assets<StandardMaterial>>,
        ResMut<ViewKick>,
    ),
    (mut landed, mut gain, mut used, mut sound): (
        MessageWriter<crate::viewmodel::bridge::StrikeLanded>,
        MessageWriter<Gain>,
        MessageWriter<ToolUsed>,
        MessageWriter<BuildSound>,
    ),
    (lib, rules): (Res<crate::viewmodel::AnimLibrary>, Res<crate::rules::Rules>),
) {
    let Ok(cam) = camera.single() else {
        blows.clear();
        return;
    };
    let now = time.elapsed_secs();
    for b in blows.read() {
        let Some(hit) = front(cam, &solids, &blockers) else { continue };
        let block = hit.part.block;
        let stuff = block.stuff();
        let speed = affinity(stuff, b.tool);
        let dir = cam.forward().as_vec3();
        let mut rng = Rng(0x9E37_79B9 ^ (now * 1000.0) as u64 ^ ((hit.point.x * 77.0) as i64 as u64) << 20);
        kick.power = lib.common.kick * if b.tool.is_some() { 0.8 } else { 0.35 };
        kick.side = 0.0;
        if b.tool.is_some() {
            landed.write(crate::viewmodel::bridge::StrikeLanded(feel(stuff)));
        }
        if let Some(tool) = b.tool
            && speed >= WEAR_FROM
        {
            used.write(ToolUsed { tool });
        }
        // Меторий в выживании берёт только шест отладки.
        if !breakable(block, rules.creative(), inv.held()) {
            debris.sparks(&mut commands, &mut materials, &mut rng, hit.point + hit.normal * 0.04, -dir, 6);
            continue;
        }
        let center = hit.world_center();
        let block_tf = Transform::from_translation(center).with_scale(Vec3::splat(grid::CELL));
        // У свободного блока ключ — его угол и метка 99 (у клеток там номер октанта до 8).
        let key = hit.free.map_or((hit.part.master(hit.cell), hit.part.mask.trailing_zeros()), |at| (at, 99));
        let wound = wounds.0.entry(key).or_insert_with(|| Wound {
            hp: block.hp(),
            last: now,
            anchor: commands.spawn((block_tf, Visibility::Visible)).id(),
        });
        let power = if b.tool.is_some() { inv.held_mods().power() } else { 1.0 };
        // Креатив: всё ломается с одного удара. Шест отладки берёт меторий так же.
        wound.hp = if rules.creative() || block == super::blocks::Block::Meteor { 0.0 } else { wound.hp - speed * power };
        wound.last = now;
        let broken = wound.hp <= 1e-3;
        debris.burst(
            &mut commands,
            &mut materials,
            &mut rng,
            Burst {
                at: if broken { center } else { hit.point + hit.normal * 0.04 },
                spread: Vec3::splat(if broken { 0.4 } else { 0.05 }),
                count: if broken { 22 } else { 4 },
                colors: block.colors(),
                size: if broken { (0.06, 0.16) } else { (0.05, 0.1) },
                speed: if broken { 2.2 } else { 1.6 },
                up: 2.2,
                push: -dir * 1.2,
                life: 1.3,
            },
        );
        if stuff == Stuff::Stone && b.tool == Some(Tool::Pickaxe) {
            debris.sparks(&mut commands, &mut materials, &mut rng, hit.point + hit.normal * 0.04, -dir, 4);
        }
        // У станций и дверей трещин нет: модель не совпадает с коробкой.
        if !broken && (block.modeled() || block.thin() || block.sloped()) {
            continue;
        }
        if !broken {
            // Трещина на самой грани: меш части нужен только чтобы спроецировать рисунок.
            let mesh = shapes::part_mesh(hit.part.mask);
            marks::hit(
                &mut commands,
                &mut mark_assets,
                &mut meshes,
                &mut scars,
                wound.anchor,
                if stuff == Stuff::Wood && hit.normal.y == 0.0 { marks::Stuff::Wood } else { marks::Stuff::Stone },
                hit.point,
                hit.normal,
                None,
                rng.next(),
                now,
                Some((&mesh, &block_tf)),
            );
            continue;
        }
        commands.entity(wound.anchor).despawn();
        wounds.0.remove(&key);
        let shown = grid::with(|g| g.shown(hit.cell)).flatten().filter(|_| hit.free.is_none());
        let Some(part) = grid::with_mut(|g| match hit.free {
            Some(at) => g.remove_free(at).map(|f| f.part),
            None => g.remove(hit.cell, hit.octant),
        })
        .flatten() else {
            continue;
        };
        gain.write(Gain { item: Item::Block(part.block), count: 1, at: center, wear: 0, mods: None });
        if let Some(s) = shown {
            gain.write(super::display::gain_of(s, center));
        }
        sound.write(BuildSound { placed: false, block: part.block, at: center });
    }
}

fn heal(mut commands: Commands, time: Res<Time>, mut wounds: ResMut<Wounds>) {
    if wounds.0.is_empty() {
        return;
    }
    let now = time.elapsed_secs();
    let old: Vec<_> = wounds.0.iter().filter(|(_, w)| now - w.last > HEAL_SECS).map(|(k, _)| *k).collect();
    for k in old {
        if let Some(w) = wounds.0.remove(&k) {
            commands.entity(w.anchor).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meteor_needs_creative_or_the_stick() {
        use crate::building::blocks::Block;
        let stick = Some(Item::DebugStick);
        for (creative, held, ok) in [(true, None, true), (true, Some(Item::Pickaxe), true), (true, stick, true), (false, stick, true), (false, None, false), (false, Some(Item::Pickaxe), false)] {
            assert_eq!(breakable(Block::Meteor, creative, held), ok, "{creative} {held:?}");
            assert!(breakable(Block::Stone, creative, held));
        }
    }

    #[test]
    fn right_tool_is_fast_others_slow_hand_slowest() {
        use Stuff::*;
        let all = [Tool::Pickaxe, Tool::Axe, Tool::Scythe, Tool::Shovel, Tool::Sword];
        let table = [
            (Stone, [1.0, 0.2, 0.2, 0.2, 0.2], 0.1),
            (Wood, [0.35, 1.0, 0.25, 0.25, 0.25], 0.15),
            (Hay, [0.3, 0.4, 1.0, 0.3, 0.3], 0.2),
            (Glass, [1.0, 1.0, 1.0, 1.0, 1.0], 0.8),
        ];
        for (stuff, want, hand) in table {
            for (t, w) in all.into_iter().zip(want) {
                assert_eq!(affinity(stuff, Some(t)), w, "{stuff:?} {t:?}");
                assert!(w > hand);
            }
            assert_eq!(affinity(stuff, None), hand);
        }
        assert_eq!(affinity(Stone, Some(Tool::Hammer)), 1.0);
    }
}
