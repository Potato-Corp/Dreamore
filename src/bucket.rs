//! Вёдра (правки 2026-12-17): пустое, с водой, с хомячком и с серным облаком.
//!
//! - ПКМ пустым ведром: вода (море, речка, пруд) → ведро с водой; хомячок → ведро с хомячком (он остаётся той же
//!   раскраски: её номер лежит в `Mods::parts[0]`); серный пар в шахте → ведро с серным облаком.
//! - ПКМ полным: вода по грядке поливает 5×5 (`farm::right_click`), мимо — выливается; хомячок вылезает на землю;
//!   облако выплёскивается перед собой: `CLOUD_SECS` секунд газа, который жжёт и мутит, как серная река
//!   (`camp::sulfur::burn`), а хомячки от него прячутся. Ведро всегда остаётся.
//! - Сеть: животных ведёт хост, поэтому гость просит забрать (`Change::HamTake`) и выпустить (`Change::HamPut`);
//!   облако рассылается всем (`Change::Cloud`).

use crate::camp::{mine, sulfur};
use crate::critters::hamster::{Coat, HamsterPut, look_unpack};
use crate::critters::{CritterAim, Kind, Look, NetCritter};
use crate::drops::{Aiming, Interact};
use crate::inventory::{Gain, Inventory, InventoryUi, Item, Mods};
use crate::net::wire::Change;
use crate::player::{MouseCaptured, PlayerCamera};
use crate::sound::{SfxId, play_at};
use crate::structures::geo::{Geo, Rgb, shade};
use crate::world::terrain;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use std::f32::consts::{PI, TAU};

/// Докуда достаёт ведро, м.
const REACH: f32 = 3.2;
/// Облако: радиус, м, сколько висит и за сколько тает, с.
const CLOUD_R: f32 = 1.7;
const CLOUD_SECS: f32 = 14.0;
const CLOUD_FADE: f32 = 2.5;

/// Серное облако из ведра.
#[derive(Component)]
pub struct Cloud {
    t: f32,
}

impl Cloud {
    /// Радиус сейчас, м: быстро раздувается, под конец тает.
    pub fn radius(&self) -> f32 {
        let grow = (self.t / 0.7).clamp(0.0, 1.0);
        CLOUD_R * (1.0 - (1.0 - grow) * (1.0 - grow)) * self.fade()
    }

    /// Сколько газа осталось (1 — полное облако).
    fn fade(&self) -> f32 {
        ((CLOUD_SECS - self.t) / CLOUD_FADE).clamp(0.0, 1.0)
    }
}

/// Поставить облако (своё или пришедшее по сети).
#[derive(Message, Clone, Copy)]
pub struct PutCloud(pub Vec3);

/// Что отправить в сеть.
#[derive(Resource, Default)]
pub struct Outbox(Vec<Change>);

/// Цель подсказок «набрать».
#[derive(Component)]
struct Spot;

#[derive(Resource)]
struct CloudAssets {
    puff: Handle<Mesh>,
}

/// Клуб облака: место в облаке радиусом 1, размер, свой сдвиг по времени.
#[derive(Component)]
struct Puff {
    home: Vec3,
    size: f32,
    phase: f32,
}

/// Клубов в облаке.
const PUFFS: usize = 34;

/// Клубящийся газ (`sulfur_cloud.wesl`): рваные края, светлый верх, тёмный низ.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct CloudMaterial {
    /// x — сколько газа осталось (0..1), y — свой сдвиг узора.
    #[uniform(0)]
    look: Vec4,
}

impl Material for CloudMaterial {
    fn fragment_shader() -> ShaderRef {
        "shaders/sulfur_cloud.wesl".into()
    }
    /// Газ полупрозрачный: клубы просвечивают друг сквозь друга.
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

/// Место и размер клуба: внизу широкие, к верху меньше; спиралью, без одинаковых рядов.
fn puff(k: usize) -> Puff {
    let t = (k as f32 + 0.5) / PUFFS as f32;
    let a = k as f32 * 2.4;
    let r = (1.0 - t * t).sqrt() * (0.22 + 0.56 * ((k * 5 % 7) as f32 / 6.0));
    Puff { home: Vec3::new(a.cos() * r, -0.60 + 1.15 * t * t, a.sin() * r), size: 0.48 - 0.20 * t + 0.10 * ((k * 3 % 5) as f32 / 4.0), phase: k as f32 * 1.7 }
}

/// Клубы ворочаются: каждый ходит по своему кругу, дышит, а под конец всплывает.
fn billow(p: &Puff, t: f32, fade: f32) -> Transform {
    let w = t * 0.55 + p.phase;
    let off = Vec3::new(w.sin(), 0.6 * (w * 0.8 + 1.0).sin(), (w * 1.1).cos()) * 0.09 + Vec3::Y * (1.0 - fade) * 0.5;
    let turn = Quat::from_rotation_y(t * 0.16) * p.home;
    let s = p.size * (1.0 + 0.10 * (t * 1.3 + p.phase * 2.0).sin());
    Transform::from_translation(turn + off).with_scale(Vec3::new(s, s * 0.86, s)).with_rotation(Quat::from_rotation_y(p.phase + t * 0.2))
}

pub struct BucketPlugin;

impl Plugin for BucketPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Outbox>()
            .add_plugins(MaterialPlugin::<CloudMaterial>::default())
            .add_message::<PutCloud>()
            .add_systems(Startup, setup)
            .add_systems(Update, (aim.in_set(Aiming), (click.run_if(crate::menu::playing), command, clouds).chain().after(Aiming)));
    }
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>) {
    commands.spawn((Spot, Transform::default(), Visibility::Hidden));
    let mut g = Geo::default();
    g.blob(Vec3::ZERO, Vec3::ONE, [1.0; 3], 0.07, 3);
    commands.insert_resource(CloudAssets { puff: meshes.add(g.build()) });
}

/// Что зачерпнёт пустое ведро под взглядом.
enum Scoop {
    Hamster(Entity, Coat),
    Water(Vec3),
    Sulfur(Vec3),
}

fn solid(p: Vec3) -> bool {
    if p.y < mine::MINE_TOP { mine::solid(p) } else { p.y < terrain::surface_y(p.x, p.z) || crate::building::grid::solid(p) }
}

/// Точка перед собой, куда выплеснуть: до стены или земли, не дальше `max`.
fn ahead(cam: &GlobalTransform, max: f32) -> Vec3 {
    let (o, d) = (cam.translation(), cam.forward().as_vec3());
    let mut p = o;
    for i in 1..=(max / 0.15) as i32 {
        let q = o + d * (i as f32 * 0.15);
        if solid(q) {
            break;
        }
        p = q;
    }
    p
}

fn scoop(cam: &GlobalTransform, aim: &CritterAim, looks: &Query<(&crate::critters::Critter, &Look)>, streams: &sulfur::Streams) -> Option<(Scoop, f32)> {
    if let Some((e, d)) = aim.0.filter(|a| a.1 < REACH)
        && let Ok((c, look)) = looks.get(e)
        && c.kind == Kind::Hamster
    {
        return Some((Scoop::Hamster(e, look_unpack(look.0).0), d));
    }
    if let Some((at, d)) = crate::rules::water_under(cam) {
        return Some((Scoop::Water(at), d));
    }
    let (o, d) = (cam.translation(), cam.forward().as_vec3());
    if o.y > mine::MINE_TOP {
        return None;
    }
    for i in 1..=(REACH / 0.15) as i32 {
        let t = i as f32 * 0.15;
        let p = o + d * t;
        if streams.list.iter().any(|s| s.touches(p)) {
            return Some((Scoop::Sulfur(p), t));
        }
        if solid(p) {
            break;
        }
    }
    None
}

fn aim(
    inv: Res<Inventory>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    critter: Res<CritterAim>,
    looks: Query<(&crate::critters::Critter, &Look)>,
    streams: Res<sulfur::Streams>,
    spot: Query<Entity, With<Spot>>,
    mut interact: ResMut<Interact>,
) {
    let (Some(Item::Bucket), Ok(cam), Ok(e)) = (inv.held(), cam.single(), spot.single()) else { return };
    if let Some((what, d)) = scoop(cam, &critter, &looks, &streams) {
        let text = match what {
            Scoop::Hamster(..) => "[ПКМ] Посадить в ведро",
            Scoop::Water(_) => "[ПКМ] Набрать воды",
            Scoop::Sulfur(_) => "[ПКМ] Набрать серного облака",
        };
        interact.offer(e, d, text.into());
    }
}

/// Раскраска хомячка в ведре.
pub fn coat_of(parts: [u8; 3]) -> Coat {
    Coat::ALL[(parts[0] as usize).min(Coat::ALL.len() - 1)]
}

#[allow(clippy::too_many_arguments)]
fn click(
    mut commands: Commands,
    mouse: Res<ButtonInput<MouseButton>>,
    captured: Res<MouseCaptured>,
    (ui, chat, rules, net): (Res<InventoryUi>, Res<crate::chat::ChatState>, Res<crate::rules::Rules>, Res<crate::net::Net>),
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    (critter, streams): (Res<CritterAim>, Res<sulfur::Streams>),
    looks: Query<(&crate::critters::Critter, &Look)>,
    ids: Query<&NetCritter>,
    mut inv: ResMut<Inventory>,
    (mut gain, mut put, mut cloud): (MessageWriter<Gain>, MessageWriter<HamsterPut>, MessageWriter<PutCloud>),
    mut out: ResMut<Outbox>,
    mut ripples: ResMut<crate::water::WaterRipples>,
) {
    if !mouse.just_pressed(MouseButton::Right) || !captured.0 || ui.open || chat.open || rules.spectator() {
        return;
    }
    let (Some(st), Ok(cam)) = (inv.held_stack(), cam.single()) else { return };
    let (sel, parts) = (inv.selected, st.mods.parts);
    let eye = cam.translation();
    let front = eye + cam.forward().as_vec3() * 0.8;
    let (item, mods, at) = match st.item {
        Item::Bucket => {
            let Some((what, _)) = scoop(cam, &critter, &looks, &streams) else { return };
            match what {
                Scoop::Hamster(e, coat) => {
                    if let (true, Ok(id)) = (net.is_guest(), ids.get(e)) {
                        out.0.push(Change::HamTake { id: id.0 });
                    }
                    commands.entity(e).try_despawn();
                    play_at(SfxId::Pickup, front);
                    let n = Coat::ALL.iter().position(|c| *c == coat).unwrap_or(0) as u8;
                    (Item::HamsterBucket, Some(Mods { parts: [n, 0, 0], name: None }), front)
                }
                Scoop::Water(at) => {
                    ripples.add(at.xz(), 0.9);
                    play_at(SfxId::SplashSmall, at);
                    (Item::WaterBucket, None, at)
                }
                Scoop::Sulfur(at) => {
                    play_at(SfxId::Gasp, at);
                    (Item::SulfurBucket, None, at)
                }
            }
        }
        Item::WaterBucket => {
            let at = ahead(cam, REACH);
            if crate::water::depth_at(at) > 0.0 {
                ripples.add(at.xz(), 0.9);
            }
            play_at(SfxId::Splash, at);
            (Item::Bucket, None, front)
        }
        Item::HamsterBucket => {
            // Только на землю: в шахте и в воздухе он остаётся в ведре.
            let Some(at) = crate::mining::ground_point(eye, cam.forward().as_vec3(), REACH).filter(|p| eye.y > mine::MINE_TOP && crate::water::depth_at(*p) <= 0.0) else { return };
            if net.is_guest() {
                out.0.push(Change::HamPut { at: at.to_array(), coat: parts[0] });
            } else {
                put.write(HamsterPut { at, coat: coat_of(parts) });
            }
            play_at(SfxId::Grass, at);
            (Item::Bucket, None, front)
        }
        Item::SulfurBucket => {
            let at = ahead(cam, 4.0);
            cloud.write(PutCloud(at));
            out.0.push(Change::Cloud { at: at.to_array() });
            (Item::Bucket, None, front)
        }
        _ => return,
    };
    if inv.use_one(sel) {
        gain.write(Gain { item, count: 1, at, wear: 0, mods });
    }
}

/// Отладка: `/bucket cloud` — облако перед собой (для снимков).
fn command(mut cmds: MessageReader<crate::chat::ChatCommand>, cam: Query<&GlobalTransform, With<PlayerCamera>>, mut cloud: MessageWriter<PutCloud>) {
    for c in cmds.read() {
        if crate::DEV
            && c.0.trim() == "bucket cloud"
            && let Ok(cam) = cam.single()
        {
            cloud.write(PutCloud(ahead(cam, 4.0)));
        }
    }
}

/// Новые облака, их размер и конец; хомячки рядом прячутся.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn clouds(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<CloudAssets>,
    (net, screen): (Res<crate::net::Net>, Res<crate::menu::Screen>),
    mut new: MessageReader<PutCloud>,
    mut q: Query<(Entity, &mut Cloud, &mut Transform, &MeshMaterial3d<CloudMaterial>)>,
    mut puffs: Query<(&Puff, &ChildOf, &mut Transform), Without<Cloud>>,
    mut mats: ResMut<Assets<CloudMaterial>>,
    mut hams: Query<(&mut crate::critters::hamster::Hamster, &Transform), (Without<Cloud>, Without<Puff>)>,
) {
    for PutCloud(at) in new.read() {
        play_at(SfxId::Gust, *at);
        // Свой материал у каждого облака: оно тает само по себе.
        let mat = mats.add(CloudMaterial { look: Vec4::new(1.0, at.x * 3.7 + at.z * 1.9, 0.0, 0.0) });
        commands
            .spawn((Cloud { t: 0.0 }, MeshMaterial3d(mat.clone()), Transform::from_translation(*at).with_scale(Vec3::splat(0.01)), Visibility::default()))
            .with_children(|c| {
                for p in (0..PUFFS).map(puff) {
                    let tf = billow(&p, 0.0, 1.0);
                    c.spawn((p, Mesh3d(assets.puff.clone()), MeshMaterial3d(mat.clone()), tf, NotShadowCaster, NotShadowReceiver));
                }
                c.spawn((PointLight { color: Color::srgb(0.80, 1.0, 0.35), intensity: 26_000.0, range: 6.0, shadow_maps_enabled: false, ..default() }, Transform::default()));
            });
    }
    for (p, parent, mut tf) in &mut puffs {
        if let Ok((_, c, ..)) = q.get(parent.parent()) {
            *tf = billow(p, c.t, c.fade());
        }
    }
    for (e, mut c, mut tf, mat) in &mut q {
        c.t += time.delta_secs();
        let left = matches!(*screen, crate::menu::Screen::Main | crate::menu::Screen::Worlds | crate::menu::Screen::Create);
        if left || c.t >= CLOUD_SECS {
            commands.entity(e).despawn();
            continue;
        }
        let r = c.radius();
        tf.scale = Vec3::new(r, r * 0.8, r).max(Vec3::splat(0.01));
        let fade = c.fade();
        if mats.get(&mat.0).is_some_and(|m| m.look.x != fade)
            && let Some(mut m) = mats.get_mut(&mat.0)
        {
            m.look.x = fade;
        }
        if !net.is_guest() {
            for (mut h, at) in &mut hams {
                if at.translation.distance(tf.translation) < r + 0.8 {
                    crate::critters::hamster::scare(&mut h);
                }
            }
        }
    }
}

// ---------- Сеть ----------

/// Свои события для сети. Забранного хомячка гость больше не показывает, даже если кадр хоста ещё с ним.
pub fn collect(world: &mut World) -> Vec<Change> {
    let list = std::mem::take(&mut world.resource_mut::<Outbox>().0);
    for c in &list {
        if let Change::HamTake { id } = c {
            crate::net::sync_critters::guest_take(world, *id);
        }
    }
    list
}

/// Хост: просьба гостя о хомячке. `true` — это она (дальше не рассылать).
pub fn host_ask(world: &mut World, c: &Change) -> bool {
    match c {
        Change::HamTake { id } => crate::net::sync_critters::host_take(world, *id),
        Change::HamPut { at, coat } => {
            world.write_message(HamsterPut { at: Vec3::from(*at), coat: coat_of([*coat, 0, 0]) });
        }
        _ => return false,
    }
    true
}

// ---------- Модель ----------

const TIN: Rgb = [0.88, 0.90, 0.93];
const TIN_DARK: Rgb = [0.56, 0.59, 0.65];

/// Модель ведра в руке и на земле, м; низ чуть ниже хвата. `None` — не ведро.
pub fn mesh(item: Item, parts: [u8; 3]) -> Option<Mesh> {
    if !matches!(item, Item::Bucket | Item::WaterBucket | Item::HamsterBucket | Item::SulfurBucket) {
        return None;
    }
    let mut g = Geo::default();
    g.kind = Some(0);
    // Снаружи вверх, через валик и внутрь до дна: видно, что внутри пусто.
    let side: [(f32, f32); 12] = [(0.001, -0.03), (0.062, -0.03), (0.066, -0.026), (0.074, 0.03), (0.0765, 0.034), (0.0765, 0.042), (0.076, 0.045), (0.090, 0.135), (0.095, 0.139), (0.095, 0.146), (0.088, 0.148), (0.085, 0.140)];
    g.lathe(Vec3::ZERO, &side, 22, |k| match k {
        4 | 5 | 8..=10 => shade(TIN, 1.18),
        0..=2 => TIN_DARK,
        _ => TIN,
    });
    g.lathe(Vec3::ZERO, &[(0.085, 0.140), (0.060, -0.020), (0.001, -0.020)], 22, |k| if k == 0 { shade(TIN, 0.8) } else { shade(TIN_DARK, 0.75) });
    // Ушки и дужка, откинутая назад.
    let arc: Vec<Vec3> = (0..=14)
        .map(|i| {
            let a = i as f32 / 14.0 * PI;
            Vec3::new(a.cos() * 0.094, 0.130 + a.sin() * 0.045, a.sin() * 0.095)
        })
        .collect();
    g.rope(&arc, 0.0045, TIN_DARK);
    for s in [-1.0f32, 1.0] {
        g.blob(Vec3::new(s * 0.094, 0.130, 0.0), Vec3::new(0.009, 0.013, 0.013), TIN_DARK, 0.0, 1);
    }
    let mut extra = None;
    match item {
        Item::WaterBucket => {
            g.surface(16, 5, false, |u, v| {
                let (a, r) = (u * TAU, 0.0845 * v.max(0.001));
                let wave = (a * 3.0).sin() * 0.0015 * v + 0.137;
                let c = if v > 0.8 || (a * 2.0 + v * 9.0).sin() > 0.86 { [0.75, 0.94, 1.0] } else { [0.25, 0.62, 1.0] };
                (Vec3::new(a.cos() * r, wave, a.sin() * r), c)
            });
        }
        Item::HamsterBucket => extra = Some(crate::critters::hamster::bucket_mesh(coat_of(parts))),
        Item::SulfurBucket => {
            for i in 0..11 {
                let a = i as f32 * 2.4;
                let d = if i == 0 { 0.0 } else { 0.022 + 0.034 * ((i * 7 % 11) as f32 / 11.0) };
                let y = 0.135 + 0.055 * ((i * 5 % 11) as f32 / 11.0);
                let r = 0.036 - 0.012 * ((i * 3 % 11) as f32 / 11.0);
                let c = if i % 3 == 0 { [0.95, 1.0, 0.52] } else if i % 3 == 1 { [0.80, 0.93, 0.32] } else { [0.60, 0.80, 0.22] };
                g.blob(Vec3::new(a.cos() * d, y, a.sin() * d), Vec3::new(r, r * 0.85, r), shade(c, 1.7), 0.08, i);
            }
        }
        _ => {}
    }
    let mut m = g.build();
    if let Some(e) = extra {
        m.merge(&e).ok()?;
    }
    if let Some(VertexAttributeValues::Float32x4(c)) = m.attribute_mut(Mesh::ATTRIBUTE_COLOR) {
        c.iter_mut().for_each(|c| c[3] = 1.0);
    }
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Клубы не вылетают далеко за облако, которое жжёт, и заполняют его середину.
    #[test]
    fn puffs_fill_the_cloud() {
        for t in [0.0, 3.0, 9.0] {
            let list: Vec<Transform> = (0..PUFFS).map(|k| billow(&puff(k), t, 1.0)).collect();
            assert!(list.iter().all(|p| p.translation.length() + p.scale.x < 1.6));
            assert!(list.iter().any(|p| p.translation.length() < p.scale.x));
        }
    }

    #[test]
    fn cloud_grows_holds_and_fades() {
        let r = |t: f32| Cloud { t }.radius();
        assert_eq!(r(0.0), 0.0);
        assert!((r(3.0) - CLOUD_R).abs() < 1e-4);
        assert!(r(CLOUD_SECS - 1.0) < CLOUD_R * 0.5 && r(CLOUD_SECS) == 0.0);
    }

    #[test]
    fn every_bucket_has_a_sound_mesh_and_coat_survives() {
        let mut seen = Vec::new();
        for item in [Item::Bucket, Item::WaterBucket, Item::HamsterBucket, Item::SulfurBucket] {
            let m = mesh(item, [0; 3]).unwrap();
            let Some(VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
            assert!(p.iter().flatten().all(|v| v.is_finite() && v.abs() < 0.35), "{item:?}");
            assert!(!seen.contains(&p.len()), "{item:?} как другое ведро");
            seen.push(p.len());
            assert_eq!(item.max_stack() == 1, item != Item::Bucket);
        }
        assert!(mesh(Item::Stone, [0; 3]).is_none());
        // Раскраска хомячка переживает сохранение.
        for (n, c) in Coat::ALL.into_iter().enumerate() {
            let text = Mods { parts: [n as u8, 0, 0], name: None }.to_text();
            assert_eq!(coat_of(Mods::from_words(Item::HamsterBucket, &[text.as_str()]).parts), c);
        }
    }

    /// Правый клик целиком: хомячок в ведро (той же раскраски) и обратно на землю, вода — вылить, сера — облако.
    #[test]
    fn clicks_fill_and_empty_the_bucket() {
        let _s = terrain::lock_seed(0);
        crate::water::refresh_sea();
        let mut app = App::new();
        app.insert_resource(MouseCaptured(true))
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<InventoryUi>()
            .init_resource::<crate::chat::ChatState>()
            .init_resource::<crate::rules::Rules>()
            .init_resource::<crate::net::Net>()
            .init_resource::<CritterAim>()
            .init_resource::<sulfur::Streams>()
            .init_resource::<Outbox>()
            .init_resource::<crate::water::WaterRipples>()
            .add_message::<Gain>()
            .add_message::<HamsterPut>()
            .add_message::<PutCloud>()
            .insert_resource(Inventory::empty())
            .add_systems(Update, click);
        let ground = Vec3::new(-120.0, terrain::surface_y(-120.0, -110.0), -110.0);
        let look = Transform::from_translation(ground + Vec3::new(0.0, 1.7, 0.8)).looking_at(ground, Vec3::Y);
        app.world_mut().spawn((PlayerCamera, GlobalTransform::from(look)));
        let mut use_it = |app: &mut App, item: Item, parts: [u8; 3]| -> Vec<(Item, Option<Mods>)> {
            app.world_mut().resource_mut::<Messages<Gain>>().clear();
            app.world_mut().resource_mut::<Inventory>().slots[0] = Some(crate::inventory::Stack { mods: Mods { parts, name: None }, ..crate::inventory::Stack::new(item, 1) });
            let mut m = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            m.reset_all();
            m.press(MouseButton::Right);
            app.update();
            app.world_mut().resource_mut::<Messages<Gain>>().drain().map(|g| (g.item, g.mods)).collect()
        };
        assert!(use_it(&mut app, Item::Bucket, [0; 3]).is_empty(), "на траве набирать нечего");
        let ham = app.world_mut().spawn((crate::critters::Critter { kind: Kind::Hamster, radius: 0.2 }, Look(crate::critters::hamster::look_pack(Coat::Golden, 1.0)))).id();
        app.world_mut().resource_mut::<CritterAim>().0 = Some((ham, 1.5));
        let got = use_it(&mut app, Item::Bucket, [0; 3]);
        assert!(matches!(got[..], [(Item::HamsterBucket, Some(m))] if coat_of(m.parts) == Coat::Golden), "{got:?}");
        assert!(app.world().get_entity(ham).is_err(), "хомячок уехал в ведре");
        app.world_mut().resource_mut::<CritterAim>().0 = None;
        assert!(matches!(use_it(&mut app, Item::HamsterBucket, [3, 0, 0])[..], [(Item::Bucket, _)]));
        let put: Vec<Coat> = app.world_mut().resource_mut::<Messages<HamsterPut>>().drain().map(|p| p.coat).collect();
        assert_eq!(put, [Coat::ALL[3]]);
        assert!(matches!(use_it(&mut app, Item::WaterBucket, [0; 3])[..], [(Item::Bucket, _)]));
        assert!(matches!(use_it(&mut app, Item::SulfurBucket, [0; 3])[..], [(Item::Bucket, _)]));
        assert_eq!(app.world().resource::<Messages<PutCloud>>().len(), 1);
        assert!(matches!(app.world().resource::<Outbox>().0[..], [Change::Cloud { .. }]), "облако увидят все");
    }

    /// Хост выпускает хомячка гостя; облако не просьба, его рассылают всем.
    #[test]
    fn host_takes_only_hamster_asks() {
        let mut w = World::new();
        w.init_resource::<Messages<HamsterPut>>();
        assert!(host_ask(&mut w, &Change::HamPut { at: [1.0, 2.0, 3.0], coat: 4 }));
        assert_eq!(w.resource::<Messages<HamsterPut>>().len(), 1);
        assert!(!host_ask(&mut w, &Change::Cloud { at: [0.0; 3] }));
    }
}
