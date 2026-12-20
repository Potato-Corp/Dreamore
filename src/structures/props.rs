//! Отдельные вещи построек: бочки, ящики, вагонетки.
//!
//! Живут своими сущностями поверх общего меша постройки: у каждой своя коробка столкновений
//! (`collide::set_prop`), они ломаются ударами инструментов (ресурсы — в инвентарь), бочку
//! сдвигает тяжёлый брошенный предмет, на вагонетке с колеёй можно ехать (E — сесть, W/S, пробел — выйти).
//! Сломанные запоминаются в сохранении (`propgone`), сдвинутые — нет (встают на место).

use super::collide;
use super::models::{PropKind, PropSpec};
use super::sites::{self, Site};
use crate::drops::{Dropped, Interact};
use crate::hands::Strike;
use crate::inventory::{Gain, Item, Notice, Tool};
use crate::item_physics::ItemBody;
use crate::player::{Player, PlayerCamera};
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};
use std::collections::HashSet;

/// Ключ вещи: номер места и номер вещи в постройке.
pub fn key(site: u32, idx: usize) -> u64 {
    ((site as u64) << 16) | idx as u64
}

/// Сломанные вещи (сохраняются).
#[derive(Resource, Default)]
pub struct BrokenProps(pub HashSet<u64>);

/// На какой вагонетке едет игрок.
#[derive(Resource, Default)]
pub struct Ride(pub Option<Entity>);

#[derive(Component)]
pub struct Prop {
    pub key: u64,
    kind: PropKind,
    hp: u8,
    /// Половины коробки (x, полувысота, z) в осях вещи.
    half: Vec3,
    yaw: f32,
    vel: Vec2,
    /// Покачивание после удара.
    shake: f32,
    track: Option<Track>,
    /// Палатка завалилась.
    fallen: bool,
    /// Постройка, где вещь стоит (для бочек в шахте: ходы); у поставленных игроком нет.
    site: Option<Site>,
}

impl Prop {
    pub fn barrel(&self) -> bool {
        self.kind == PropKind::Barrel
    }
}

struct Track {
    pts: Vec<Vec3>,
    /// Длина колеи до каждой точки.
    at: Vec<f32>,
    s: f32,
    speed: f32,
}

impl Track {
    fn new(pts: Vec<Vec3>) -> Self {
        let mut at = vec![0.0];
        for w in pts.windows(2) {
            at.push(at.last().copied().unwrap_or(0.0) + w[0].distance(w[1]));
        }
        Track { pts, at, s: 0.0, speed: 0.0 }
    }

    fn total(&self) -> f32 {
        self.at.last().copied().unwrap_or(0.0)
    }

    /// Точка и направление на длине `s`.
    fn sample(&self, s: f32) -> (Vec3, Vec3) {
        let s = s.clamp(0.0, self.total());
        let i = self.at.partition_point(|a| *a <= s).clamp(1, self.pts.len() - 1);
        let (a, b) = (self.pts[i - 1], self.pts[i]);
        let len = (self.at[i] - self.at[i - 1]).max(1e-4);
        let t = ((s - self.at[i - 1]) / len).clamp(0.0, 1.0);
        (a.lerp(b, t), (b - a).normalize_or(Vec3::Z))
    }
}

fn max_hp(kind: PropKind) -> u8 {
    match kind {
        PropKind::Barrel => 3,
        PropKind::Crate => 2,
        PropKind::Cart | PropKind::ChestCart => 5,
        PropKind::Tent | PropKind::Bed => 3,
    }
}

/// Коробка вещи в мире (вдоль осей, с учётом поворота).
fn world_box(p: &Prop, at: Vec3) -> (Vec3, Vec3) {
    let (s, c) = p.yaw.sin_cos();
    let hx = c.abs() * p.half.x + s.abs() * p.half.z;
    let hz = s.abs() * p.half.x + c.abs() * p.half.z;
    (at - Vec3::new(hx, 0.0, hz), at + Vec3::new(hx, p.half.y * 2.0, hz))
}

/// Что лежит в бочках (ключ вещи → клетки), сохраняется. Бочка — хранилище как сундук.
#[derive(Resource, Default)]
pub struct BarrelStores(pub std::collections::HashMap<u64, [Option<crate::inventory::Stack>; crate::inventory::CHEST_SLOTS]>);

/// Лут бочек построек: еда, свет, мелочи.
const BARREL_LOOT: [(Item, u32); 8] = [(Item::Bread, 2), (Item::Charcoal, 4), (Item::Berries, 4), (Item::Rope, 2), (Item::Torch, 2), (Item::Coin, 2), (Item::Fiber, 5), (Item::WaterBottle, 1)];

/// Сундук вагонетки в заброшенной шахте: хлеб, уголь, железная руда, яблоки, факелы.
pub(crate) const CHEST_CART_LOOT: [(Item, u32); 5] = [(Item::Bread, 3), (Item::Ore(crate::camp::ore::Mineral::Coal), 5), (Item::Ore(crate::camp::ore::Mineral::Iron), 4), (Item::Apple, 3), (Item::Torch, 3)];

/// Содержимое бочки или сундука вагонетки: уже известное или новое (у построек — лут, у своих — пусто).
fn barrel_store(stores: &mut BarrelStores, key: u64, from_site: bool, kind: PropKind) -> crate::craft::ChestStore {
    let slots = *stores.0.entry(key).or_insert_with(|| {
        let empty = [None; crate::inventory::CHEST_SLOTS];
        match (from_site, kind) {
            (true, PropKind::ChestCart) => super::scatter(
                CHEST_CART_LOOT.iter().map(|(item, n)| crate::inventory::Stack::new(*item, *n)),
                key.wrapping_mul(0xA24B_AED4_963E_E407) ^ crate::world::terrain::world_seed() as u64,
            ),
            (true, _) => super::roll_loot(&BARREL_LOOT, key.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ crate::world::terrain::world_seed() as u64),
            _ => empty,
        }
    });
    crate::craft::ChestStore(slots)
}

/// Для сети: содержимое бочки или сундука вагонетки постройки, даже если она ещё не подгружена.
pub(crate) fn shared_store(stores: &mut BarrelStores, key: u64, cart: bool) -> [Option<crate::inventory::Stack>; crate::inventory::CHEST_SLOTS] {
    barrel_store(stores, key, true, if cart { PropKind::ChestCart } else { PropKind::Barrel }).0
}

impl Prop {
    /// Хранилище из постройки мира (общее для всех игроков): сундук ли это вагонетки.
    pub(crate) fn shared(&self) -> Option<bool> {
        (self.key & PLACED == 0 && has_store(self.kind)).then_some(self.kind == PropKind::ChestCart)
    }
}

/// Вещь с хранилищем (открывается E как сундук).
fn has_store(kind: PropKind) -> bool {
    matches!(kind, PropKind::Barrel | PropKind::ChestCart)
}

/// Точка возрождения у кровати игрока (E по кровати): место и ключ кровати (0 — кровать хижины).
/// Вторым — где игрок стоял, когда нажал E: там точно свободно и не за стеной.
/// Сломали эту кровать — точка снова в беседке. Сохраняется (`bedspawn`).
#[derive(Resource, Default)]
pub struct BedSpawn(pub Option<(Vec3, u64)>, pub Option<Vec3>);

impl BedSpawn {
    /// Где встать после смерти: свободное место рядом с кроватью.
    pub fn stand(&self, obstacles: &crate::nature::Obstacles) -> Option<Vec3> {
        let (at, _) = self.0?;
        // Постройка вдали ещё не подгружена, её пол неизвестен: ниже пола кровати не ставим.
        let free = |q: Vec3| {
            let (lo, hi) = (q + Vec3::new(-0.28, 0.15, -0.28), q + Vec3::new(0.28, 1.7, 0.28));
            !collide::overlaps(lo, hi, u64::MAX)
                && !crate::building::grid::overlaps(lo, hi)
                && !obstacles.rock_wall(q.xz(), 0.25, q.y, 0.1)
                && obstacles.push_out_at(q.xz(), 0.28, q.y).distance(q.xz()) < 0.02
        };
        if let Some(p) = self.1
            && p.distance(at) < 4.0
            && crate::camp::mine::ground(p + Vec3::Y * 0.5) > p.y - 1.5
            && free(p)
        {
            return Some(p + Vec3::Y * 0.05);
        }
        // Между кроватью и местом нет стены (раньше можно было встать снаружи избушки).
        let open = |q: Vec3| {
            (1..=8).all(|k| {
                let s = at.lerp(q, k as f32 / 8.0) + Vec3::Y * 1.0;
                !collide::solid_at(s, 0.05) && !crate::building::grid::solid(s)
            })
        };
        for r in [1.1f32, 1.5, 2.0] {
            for k in 0..12 {
                let a = k as f32 / 12.0 * TAU;
                let p = at + Vec3::new(a.cos(), 0.0, a.sin()) * r;
                let y = crate::camp::mine::ground(p + Vec3::Y * 0.8);
                let y = collide::top_under(p, 0.1, at.y + 0.2).map_or(y, |t| t.max(y)).max(if y > at.y - 0.9 { at.y } else { y });
                let q = p.with_y(y);
                if (y - at.y).abs() < 0.9 && free(q) && open(q) {
                    return Some(q + Vec3::Y * 0.08);
                }
            }
        }
        Some(at + Vec3::Y * 0.7)
    }
}

/// Поставить вещи постройки (кроме сломанных). Возвращает их сущности.
pub fn spawn(commands: &mut Commands, site: &Site, specs: &[(PropSpec, Handle<Mesh>, Vec3)], mat: &Handle<super::StructureMat>, broken: &BrokenProps, stores: &mut BarrelStores) -> Vec<Entity> {
    let mut out = Vec::new();
    for (i, (spec, mesh, half)) in specs.iter().enumerate() {
        let k = key(site.id, i);
        if broken.0.contains(&k) {
            continue;
        }
        let track = spec.track.as_ref().map(|pts| Track::new(pts.iter().map(|p| super::to_world(site, *p)).collect()));
        let (at, yaw) = match &track {
            Some(t) => {
                let (p, dir) = t.sample(0.0);
                (p, dir.x.atan2(dir.z))
            }
            None => (super::to_world(site, spec.at), site.turn as f32 * std::f32::consts::FRAC_PI_2 + spec.yaw),
        };
        let fallen = spec.kind == PropKind::Tent && spec.size.y > 0.0;
        let prop = Prop { key: k, kind: spec.kind, hp: max_hp(spec.kind), half: *half, yaw, vel: Vec2::ZERO, shake: 0.0, track, fallen, site: Some(*site) };
        collide::set_prop(k, Some(world_box(&prop, at)));
        let kind = prop.kind;
        let mut ec = commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), Transform::from_translation(at).with_rotation(Quat::from_rotation_y(yaw)), prop));
        if has_store(kind) {
            ec.insert(barrel_store(stores, k, true, kind));
        }
        out.push(ec.id());
    }
    out
}

/// Постройку убрали: её вещи тоже.
pub fn despawn(commands: &mut Commands, list: &[Entity], props: &Query<&Prop>) {
    for e in list {
        if let Ok(p) = props.get(*e) {
            collide::set_prop(p.key, None);
        }
        if let Ok(mut ec) = commands.get_entity(*e) {
            ec.despawn();
        }
    }
}

/// Луч из камеры в коробку: расстояние до входа.
fn ray_box(o: Vec3, d: Vec3, lo: Vec3, hi: Vec3) -> Option<f32> {
    let (mut t0, mut t1) = (0.0f32, f32::MAX);
    for k in 0..3 {
        if d[k].abs() < 1e-6 {
            if o[k] < lo[k] || o[k] > hi[k] {
                return None;
            }
            continue;
        }
        let (a, b) = ((lo[k] - o[k]) / d[k], (hi[k] - o[k]) / d[k]);
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
    }
    (t0 <= t1).then_some(t0)
}

pub fn aimed<'a>(cam: &GlobalTransform, props: impl Iterator<Item = (Entity, &'a Prop, &'a Transform)>) -> Option<(Entity, f32)> {
    let (o, d) = (cam.translation(), cam.forward().as_vec3());
    props
        .filter_map(|(e, p, tf)| {
            let (lo, hi) = world_box(p, tf.translation);
            ray_box(o, d, lo - Vec3::splat(0.05), hi + Vec3::splat(0.05)).filter(|t| *t < crate::drops::REACH + 0.3).map(|t| (e, t))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Целая палатка (в завалившейся не поспать) или кровать.
fn sleepable(p: &Prop) -> bool {
    (p.kind == PropKind::Tent && !p.fallen) || p.kind == PropKind::Bed
}

/// Кровать в постройке (хижина): спится как в палатке. Невидимая метка поверх меша постройки.
#[derive(Component)]
pub struct Bed {
    pub half: Vec3,
}

/// Ближайшая кровать под прицелом (не дальше 2,5 м).
fn aimed_bed(cam: &GlobalTransform, beds: &Query<(Entity, &Bed, &GlobalTransform)>) -> Option<(Entity, f32)> {
    let (o, d) = (cam.translation(), cam.forward().as_vec3());
    beds.iter()
        .filter_map(|(e, b, tf)| {
            // Коробка кровати в её осях (постройка повёрнута).
            let inv = tf.affine().inverse();
            let (lo, hi) = (-b.half, b.half);
            let t = ray_box(inv.transform_point3(o), inv.transform_vector3(d), lo, hi)?;
            (t < 2.5).then_some((e, t))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Ночь (и поздний вечер): можно спать.
fn night(cycle: &crate::sky::DayCycle) -> bool {
    cycle.time > crate::sky::DAY_SECS - 60.0
}

/// Прицел на вагонетку с колеёй (сесть) или палатку (поспать).
pub fn aim(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    props: Query<(Entity, &Prop, &Transform)>,
    beds: Query<(Entity, &Bed, &GlobalTransform)>,
    ride: Res<Ride>,
    cycle: Res<crate::sky::DayCycle>,
    mut interact: ResMut<Interact>,
) {
    if ride.0.is_some() {
        return;
    }
    let Ok(cam) = camera.single() else { return };
    if let Some((e, t)) = aimed_bed(cam, &beds) {
        // У метки нет своего меша: без точки значок «E» висел у прицела.
        let at = beds.get(e).map_or(cam.translation(), |(_, _, tf)| tf.translation() + Vec3::Y * 0.35);
        interact.offer_at(e, t, if night(&cycle) { "[E] Лечь спать до утра (здесь возродишься)".into() } else { "[E] Возрождаться у этой кровати".into() }, at);
    }
    let Some((e, t)) = aimed(cam, props.iter()) else { return };
    let Ok((_, p, _)) = props.get(e) else { return };
    if p.kind == PropKind::ChestCart {
        interact.offer(e, t, "[E] Открыть сундук".into());
    } else if p.track.is_some() {
        interact.offer(e, t, "[E] Сесть в вагонетку".into());
    } else if p.kind == PropKind::Barrel {
        interact.offer(e, t, "[E] Открыть бочку".into());
    } else if p.kind == PropKind::Bed {
        interact.offer(e, t, if night(&cycle) { "[E] Лечь спать до утра (здесь возродишься)".into() } else { "[E] Возрождаться у этой кровати".into() });
    } else if sleepable(p) {
        interact.offer(e, t, if night(&cycle) { "[E] Залезть в палатку и поспать до утра".into() } else { "Палатка. Спать можно ночью".into() });
    }
}

/// E у целой палатки ночью: сон до рассвета (экран гаснет и светлеет).
#[allow(clippy::too_many_arguments)]
pub fn sleep(
    keys: Res<ButtonInput<KeyCode>>,
    chat: Res<crate::chat::ChatState>,
    interact: Res<Interact>,
    props: Query<(&Prop, &Transform)>,
    (beds, player): (Query<&GlobalTransform, With<Bed>>, Query<&Transform, With<Player>>),
    mut cycle: ResMut<crate::sky::DayCycle>,
    mut notice: ResMut<Notice>,
    mut fade: ResMut<SleepFade>,
    mut vitals: ResMut<crate::hud::Vitals>,
    mut spawn: ResMut<BedSpawn>,
) {
    if chat.open || !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    let Some(e) = interact.target else { return };
    // Кровать (своя или в хижине) ставит точку возрождения; палатка — нет.
    let bed = match (props.get(e), beds.get(e)) {
        (Ok((p, tf)), _) if p.kind == PropKind::Bed => Some((tf.translation, p.key)),
        (_, Ok(gt)) => Some((gt.translation() - Vec3::Y * 0.3, 0)),
        _ => None,
    };
    if bed.is_none() && !props.get(e).is_ok_and(|(p, _)| sleepable(p)) {
        return;
    }
    let set = bed.is_some_and(|b| spawn.0.is_none_or(|s| s.0.distance(b.0) > 0.3));
    if let Some(b) = bed {
        *spawn = BedSpawn(Some(b), player.single().ok().map(|t| t.translation));
    }
    if !night(&cycle) {
        notice.0 = Some(if bed.is_some() { if set { "Точка возрождения — у этой кровати".into() } else { "Ты и так возрождаешься здесь. Спать можно ночью".into() } } else { "Ещё светло. Спать можно ночью".into() });
        return;
    }
    cycle.time = 5.0;
    fade.0 = 1.6;
    // Сон в палатке возвращает всю стамину (хардкор).
    vitals.stamina = vitals.max_stamina;
    vitals.tired = false;
    notice.0 = Some(if bed.is_some() { "Ты проспал до утра. Возрождаться будешь здесь".into() } else { "Ты проспал до утра и отдохнул".into() });
}

/// E у бочки: открыть её как сундук (окно сундука, `craft::chest_sync` пишет обратно).
#[allow(clippy::too_many_arguments)]
pub fn open_barrel(
    keys: Res<ButtonInput<KeyCode>>,
    chat: Res<crate::chat::ChatState>,
    interact: Res<Interact>,
    barrels: Query<(&Prop, &crate::craft::ChestStore)>,
    mut ui: ResMut<crate::inventory::InventoryUi>,
    mut inv: ResMut<crate::inventory::Inventory>,
    mut chest: ResMut<crate::inventory::ChestView>,
    mut was_open: Local<bool>,
) {
    // Как у сундука: E, которым закрыли окно, не открывает его снова.
    let before = std::mem::replace(&mut *was_open, ui.open);
    if !keys.just_pressed(KeyCode::KeyE) || before || ui.open || chat.open {
        return;
    }
    let Some(e) = interact.target else { return };
    let Ok((_, store)) = barrels.get(e) else { return };
    chest.open = Some(e);
    chest.slots = store.0;
    crate::inventory::set_open(&mut ui, &mut inv, true);
}

/// Содержимое бочек — в общий список (переживает выгрузку постройки и сохранение).
pub fn keep_barrels(q: Query<(&Prop, &crate::craft::ChestStore), Changed<crate::craft::ChestStore>>, mut stores: ResMut<BarrelStores>) {
    for (p, s) in &q {
        stores.0.insert(p.key, s.0);
    }
}

/// Сколько ещё гаснет экран после сна (с).
#[derive(Resource, Default)]
pub struct SleepFade(pub f32);

#[derive(Component)]
pub struct SleepVeil;

pub fn sleep_fade(mut commands: Commands, time: Res<Time>, mut fade: ResMut<SleepFade>, mut q: Query<(Entity, &mut BackgroundColor), With<SleepVeil>>) {
    if fade.0 <= 0.0 {
        for (e, _) in &q {
            commands.entity(e).despawn();
        }
        return;
    }
    fade.0 = (fade.0 - time.delta_secs()).max(0.0);
    let a = (fade.0 / 1.6).clamp(0.0, 1.0).powf(0.6);
    if let Some((_, mut bg)) = q.iter_mut().next() {
        bg.0 = Color::srgba(0.0, 0.0, 0.0, a);
    } else {
        commands.spawn((
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, a)),
            GlobalZIndex(50),
            SleepVeil,
        ));
    }
}

/// E: сесть. Пока едем: W вперёд, S назад, пробел (или E) — выйти. Камера ниже, в корыте.
/// Телепорт (/tp) и режим наблюдателя высаживают сразу.
#[allow(clippy::too_many_arguments)]
pub fn ride(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    interact: Res<Interact>,
    mut ride: ResMut<Ride>,
    rules: Res<crate::rules::Rules>,
    chat: Res<crate::chat::ChatState>,
    mut props: Query<(&mut Prop, &mut Transform), Without<Player>>,
    mut player: Query<(&mut Player, &mut Transform), Without<Prop>>,
    mut sparks: ResMut<CartSparks>,
    (mut feel, time_now): (ResMut<CartFeel>, Res<Time<Real>>),
) {
    let Ok((mut pl, mut ptf)) = player.single_mut() else { return };
    let typing = chat.open;
    // Не едем — наклон камеры плавно уходит.
    if ride.0.is_none() {
        let k = (time.delta_secs() * 4.0).min(1.0);
        feel.tilt = feel.tilt.slerp(Quat::IDENTITY, k);
        feel.shake *= 1.0 - k;
        feel.last_yaw = None;
    }
    let Some(e) = ride.0 else {
        if !typing
            && !rules.spectator()
            && keys.just_pressed(KeyCode::KeyE)
            && let Some(t) = interact.target
            && let Ok((p, _)) = props.get(t)
            && p.track.is_some()
            && p.kind == PropKind::Cart
        {
            ride.0 = Some(t);
            collide::set_prop(p.key, None);
        }
        return;
    };
    let Ok((mut p, mut tf)) = props.get_mut(e) else {
        ride.0 = None;
        return;
    };
    let half = p.half;
    let seat = tf.translation + Vec3::Y * SEAT;
    // Игрока унесло (телепорт) или он стал наблюдателем — вагонетка остаётся, игрок свободен.
    if rules.spectator() || ptf.translation.distance(seat) > 3.0 {
        ride.0 = None;
        let at = tf.translation;
        collide::set_prop(p.key, Some(world_box(&p, at)));
        return;
    }
    let dt = time.delta_secs().min(1.0 / 30.0);
    let Some(t) = p.track.as_mut() else { return };
    let push = if typing { 0.0 } else { keys.pressed(KeyCode::KeyW) as i32 as f32 - keys.pressed(KeyCode::KeyS) as i32 as f32 };
    // Разгон, трение, под уклон катится сама.
    let (_, dir) = t.sample(t.s);
    t.speed += (push * 3.5 - dir.y * 9.8 * 0.6) * dt;
    t.speed *= (-0.35 * dt).exp();
    t.speed = t.speed.clamp(-6.0, 6.0);
    t.s += t.speed * dt;
    let total = t.total();
    if t.s <= 0.0 || t.s >= total {
        t.s = t.s.clamp(0.0, total);
        t.speed = 0.0;
    }
    let speed = t.speed;
    let (at, dir) = t.sample(t.s);
    tf.translation = at;
    let flat = Vec3::new(dir.x, 0.0, dir.z).normalize_or(Vec3::Z);
    p.yaw = flat.x.atan2(flat.z);
    tf.rotation = tf.rotation.slerp(tilt(p.yaw, dir), (dt * 10.0).min(1.0));
    sparks.0.push((at, flat, speed));
    // Езда (просьба 2026-12-04, «не Т-поза»): камера наклоняется со склоном, кренится в
    // поворотах наружу и дрожит на стыках рельсов, тем сильнее, чем быстрее.
    let turn = feel.last_yaw.map(|y| {
        let mut d = p.yaw - y;
        if d > PI {
            d -= TAU;
        } else if d < -PI {
            d += TAU;
        }
        d / dt.max(1e-3)
    });
    feel.last_yaw = Some(p.yaw);
    let side = Vec3::Y.cross(flat).normalize_or(Vec3::X);
    let slope = Quat::from_axis_angle(side, dir.y.clamp(-1.0, 1.0).asin());
    let lean = Quat::from_axis_angle(flat, (turn.unwrap_or(0.0) * speed.abs() * 0.035).clamp(-0.16, 0.16));
    feel.tilt = feel.tilt.slerp(lean * slope, (dt * 6.0).min(1.0));
    feel.shake = (speed.abs() / 6.0).clamp(0.0, 1.0);
    feel.t = time_now.elapsed_secs();
    // Игрок сидит в корыте: глаза ниже бортов не опускаются, но ниже, чем стоя.
    ptf.translation = at + Vec3::Y * SEAT;
    pl.velocity = Vec3::ZERO;
    pl.on_ground = true;
    let leave = !typing && (keys.just_pressed(KeyCode::Space) || keys.just_pressed(KeyCode::KeyE));
    if leave {
        // Выйти вбок, где свободно.
        let side = Vec3::Y.cross(flat).normalize_or(Vec3::X);
        let out = [side, -side].into_iter().map(|s| at + s * (half.x + 0.55)).find(|q| !blocked(*q)).unwrap_or(at - flat * (half.z + 0.6));
        ptf.translation = out.with_y(crate::camp::mine::ground(out + Vec3::Y * 0.8).max(out.y));
        ride.0 = None;
        let b = world_box(&p, at);
        collide::set_prop(p.key, Some(b));
    }
}

/// Высота ног игрока над низом вагонетки: камера ниже, чем стоя (просьба 2026-12-04).
const SEAT: f32 = super::models::CART_FLOOR - 0.55;

/// Поворот вагонетки по колее: курс и наклон на склоне (раньше ехала ровно, «в Т-позе»).
fn tilt(yaw: f32, dir: Vec3) -> Quat {
    let pitch = -dir.y.clamp(-1.0, 1.0).asin();
    Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch)
}

/// Как камеру ведёт езда в вагонетке: наклон в мире (склон и крен в повороте) и дрожь 0..1.
/// Применяет `player::camera_feel`.
#[derive(Resource, Default)]
pub struct CartFeel {
    pub tilt: Quat,
    pub shake: f32,
    pub t: f32,
    last_yaw: Option<f32>,
}

impl CartFeel {
    /// Добавка к камере в осях тела игрока (`body` — поворот игрока): поворот и сдвиг.
    pub fn camera(&self, body: Quat) -> (Quat, Vec3) {
        let q = body.inverse() * self.tilt * body;
        let t = self.t;
        let s = self.shake;
        // Стыки рельсов: частые мелкие толчки вниз и лёгкий крен.
        let jolt = ((t * 13.0).sin() * (t * 7.3).cos()).max(0.0).powi(3);
        let y = -(jolt * 0.03 + (t * 31.0).sin() * 0.004) * s;
        let roll = (t * 17.0).sin() * 0.006 * s;
        (q * Quat::from_rotation_z(roll), Vec3::Y * y)
    }
}

/// Точки вагонеток в этом кадре (место, курс, скорость) — для искр под колёсами.
#[derive(Resource, Default)]
pub struct CartSparks(Vec<(Vec3, Vec3, f32)>);

#[derive(Component)]
pub struct Spark {
    vel: Vec3,
    age: f32,
    life: f32,
}

/// Искры из-под колёс на скорости: мелкие светящиеся шарики, падают и гаснут.
#[allow(clippy::too_many_arguments)]
pub fn sparks(
    mut commands: Commands,
    time: Res<Time>,
    mut list: ResMut<CartSparks>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut assets: Local<Option<(Handle<Mesh>, Handle<StandardMaterial>)>>,
    mut q: Query<(Entity, &mut Spark, &mut Transform)>,
    mut acc: Local<f32>,
    mut seed: Local<u32>,
) {
    let dt = time.delta_secs().min(1.0 / 30.0);
    let (mesh, mat) = assets
        .get_or_insert_with(|| {
            let m = meshes.add(Sphere::new(1.0).mesh().ico(1).unwrap_or_else(|_| Sphere::new(1.0).mesh().uv(8, 6)));
            let s = mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.8, 0.4), emissive: LinearRgba::rgb(6.0, 3.2, 0.8), unlit: true, ..default() });
            (m, s)
        })
        .clone();
    let mut rnd = || {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 8) as f32 / (1u32 << 24) as f32
    };
    for (at, flat, speed) in list.0.drain(..) {
        let k = ((speed.abs() - 0.8) / 2.5).clamp(0.0, 1.0);
        if k <= 0.0 {
            continue;
        }
        *acc += dt * 60.0 * k;
        let side = Vec3::Y.cross(flat).normalize_or(Vec3::X);
        while *acc >= 1.0 {
            *acc -= 1.0;
            // Колёса: четыре угла у самого низа.
            let wheel = at + side * if rnd() < 0.5 { 0.42 } else { -0.42 } + flat * if rnd() < 0.5 { 0.5 } else { -0.5 } + Vec3::Y * 0.08;
            let back = -flat * speed.signum();
            let vel = back * (1.0 + rnd() * 2.0) + side * (rnd() - 0.5) * 1.6 + Vec3::Y * (0.6 + rnd() * 1.4);
            commands.spawn((
                Spark { vel, age: 0.0, life: 0.25 + rnd() * 0.3 },
                Mesh3d(mesh.clone()),
                MeshMaterial3d(mat.clone()),
                Transform::from_translation(wheel).with_scale(Vec3::splat(0.025)),
                bevy::light::NotShadowCaster,
            ));
        }
    }
    for (e, mut s, mut tf) in &mut q {
        s.age += dt;
        if s.age >= s.life {
            commands.entity(e).despawn();
            continue;
        }
        s.vel.y -= 9.8 * dt;
        tf.translation += s.vel * dt;
        tf.scale = Vec3::splat(0.025 * (1.0 - s.age / s.life).max(0.2));
    }
}

/// Вагонетку на колее можно толкать: игрок идёт в неё — она катится по рельсам впереди него
/// и понемногу останавливается сама. На уклоне, раз сдвинулась, катится под горку.
pub fn roll(
    time: Res<Time>,
    ride: Res<Ride>,
    mut placed: ResMut<PlacedProps>,
    player: Query<(&Player, &Transform), Without<Prop>>,
    mut props: Query<(Entity, &mut Prop, &mut Transform), Without<Player>>,
    mut sparks: ResMut<CartSparks>,
) {
    let dt = time.delta_secs().min(1.0 / 30.0);
    let pl = player.single().ok();
    for (e, mut p, mut tf) in &mut props {
        if ride.0 == Some(e) {
            continue;
        }
        let (half, yaw) = (p.half, p.yaw);
        let Some(t) = p.track.as_mut() else { continue };
        let (_, dir) = t.sample(t.s);
        let flat = dir.xz().normalize_or_zero();
        if let Some((pl, ptf)) = pl {
            // Игрок у торца или борта (в осях вагонетки), идёт вдоль колеи в её сторону.
            let rel = ptf.translation - tf.translation;
            let l = Quat::from_rotation_y(-yaw) * rel;
            let near = l.x.abs() < half.x + 0.55 && l.z.abs() < half.z + 0.55 && rel.y > -0.6 && rel.y < 1.2;
            let along = pl.velocity.xz().dot(flat);
            if near && along.abs() > 0.4 && rel.xz().dot(flat) * along < 0.0 {
                // Толкаем: вагонетка тяжёлая (просьба 2026-12-04) — разгоняется медленно и не
                // быстрее 1,6 м/с, игрок упирается в неё и идёт следом.
                let want = (along * 0.5).clamp(-1.6, 1.6);
                let acc = 1.2 * dt;
                t.speed = if along > 0.0 { t.speed.max((t.speed.max(0.05) + acc).min(want)) } else { t.speed.min((t.speed.min(-0.05) - acc).max(want)) };
            }
        }
        if t.speed.abs() < 0.03 {
            t.speed = 0.0;
            continue;
        }
        t.speed += -dir.y * 9.8 * 0.6 * dt;
        t.speed *= (-1.1 * dt).exp();
        t.speed = t.speed.clamp(-6.0, 6.0);
        t.s += t.speed * dt;
        let total = t.total();
        if t.s <= 0.0 || t.s >= total {
            t.s = t.s.clamp(0.0, total);
            t.speed = 0.0;
        }
        let speed = t.speed;
        let (at, dir) = t.sample(t.s);
        let flat = Vec3::new(dir.x, 0.0, dir.z).normalize_or(Vec3::Z);
        tf.translation = at;
        p.yaw = flat.x.atan2(flat.z);
        tf.rotation = tf.rotation.slerp(tilt(p.yaw, dir), (dt * 10.0).min(1.0));
        sparks.0.push((at, flat, speed));
        collide::set_prop(p.key, Some(world_box(&p, at)));
        if let Some(rec) = placed.list.get_mut(&p.key) {
            rec.1 = at;
            rec.2 = p.yaw;
        }
    }
}

/// Тело игрока здесь упрётся в стену хода шахты.
fn blocked(p: Vec3) -> bool {
    sites::mine_space(p).is_some_and(|(site, floor, _)| floor < site.level - 0.5 && !sites::mine_walkable(&site, site.to_local(p.xz()), 0.3))
}

/// Удар инструментом по вещи: трещит, качается, на последнем ударе разваливается.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn hit(
    mut commands: Commands,
    mut strikes: MessageReader<Strike>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut props: Query<(Entity, &mut Prop, &Transform)>,
    mut broken: ResMut<BrokenProps>,
    ride: Res<Ride>,
    mut gain: MessageWriter<Gain>,
    mut chests: Query<(&mut crate::craft::Placed, &mut Transform), Without<Prop>>,
    mut placed: ResMut<PlacedProps>,
    mut stores: ResMut<BarrelStores>,
    mut obstacles: ResMut<crate::nature::Obstacles>,
    (mut spawn, mut notice): (ResMut<BedSpawn>, ResMut<Notice>),
    (mut debris, mut materials, mut kick, lib, mut landed, time, rules): (
        ResMut<crate::mining::debris::DebrisAssets>,
        ResMut<Assets<StandardMaterial>>,
        ResMut<crate::player::ViewKick>,
        Res<crate::viewmodel::AnimLibrary>,
        MessageWriter<crate::viewmodel::bridge::StrikeLanded>,
        Res<Time>,
        Res<crate::rules::Rules>,
    ),
) {
    let Ok(cam) = camera.single() else {
        strikes.clear();
        return;
    };
    for s in strikes.read() {
        if !matches!(s.tool, Tool::Axe | Tool::Pickaxe | Tool::Hammer | Tool::Sword) {
            continue;
        }
        let Some((e, dist)) = aimed(cam, props.iter()) else { continue };
        if ride.0 == Some(e) || crate::building::grid::ray(cam.translation(), cam.forward().as_vec3(), dist).is_some() {
            continue;
        }
        let Ok((_, mut p, tf)) = props.get_mut(e) else { continue };
        let metal = matches!(p.kind, PropKind::Cart | PropKind::ChestCart);
        // Топор по дереву, кирка/молот по железу, меч по ткани ломают быстрее.
        let fast = matches!((metal, s.tool), (false, Tool::Axe) | (true, Tool::Pickaxe | Tool::Hammer)) || (p.kind == PropKind::Tent && s.tool == Tool::Sword);
        p.hp = if rules.creative() { 0 } else { p.hp.saturating_sub(if fast { 2 } else { 1 }) };
        p.shake = 1.0;
        use crate::viewmodel::viewmodel_anim::Material as M;
        landed.write(crate::viewmodel::bridge::StrikeLanded(if metal { M::Rock } else { M::Wood }));
        kick.power = lib.common.kick * 0.8;
        kick.side = 0.0;
        let dir = cam.forward().as_vec3();
        let gone = p.hp == 0;
        let centre = tf.translation + Vec3::Y * p.half.y;
        let mut rng = crate::mining::debris::Rng(0x7A11_C0DE ^ (time.elapsed_secs() * 1000.0) as u64);
        let colors = if p.kind == PropKind::Tent {
            vec![[0.82, 0.75, 0.58], [0.66, 0.60, 0.46], [0.55, 0.39, 0.25]]
        } else if metal { vec![[0.40, 0.38, 0.38], [0.52, 0.31, 0.18], [0.30, 0.30, 0.33]] } else { vec![[0.66, 0.46, 0.28], [0.40, 0.26, 0.15], [0.86, 0.68, 0.42]] };
        debris.burst(
            &mut commands,
            &mut materials,
            &mut rng,
            crate::mining::debris::Burst {
                at: if gone { centre } else { cam.translation() + dir * (dist - 0.05).max(0.2) },
                spread: Vec3::splat(if gone { 0.4 } else { 0.05 }),
                count: if gone { 24 } else { 5 },
                colors,
                size: (0.05, 0.13),
                speed: 1.8,
                up: 2.3,
                push: -dir * 1.5,
                life: 1.3,
            },
        );
        if !gone {
            continue;
        }
        // Что выпало.
        let r = (time.elapsed_secs() * 7.13).fract();
        let drops: Vec<(Item, u32)> = match p.kind {
            // Бочка, палатка и вагонетка выпадают целиком: их можно поставить снова.
            PropKind::Barrel => vec![(Item::Barrel, 1)],
            PropKind::Crate => vec![(Item::Wood, 1 + (r * 2.0) as u32), ([Item::Rope, Item::Charcoal, Item::Fiber, Item::Torch][(r * 4.0) as usize % 4], 1)],
            PropKind::Cart => vec![(Item::Minecart, 1)],
            PropKind::ChestCart => vec![(Item::ChestCart, 1)],
            PropKind::Tent => vec![(Item::Tent, 1)],
            PropKind::Bed => vec![(Item::Bed, 1)],
        };
        if spawn.0.is_some_and(|s| s.1 == p.key) {
            spawn.0 = None;
            notice.0 = Some("Кровать сломана: возрождаться будешь в беседке".into());
        }
        for (item, count) in drops.into_iter().filter(|d| d.1 > 0) {
            gain.write(Gain { item, count, at: centre, wear: 0, mods: None });
        }
        // Что было в бочке — тоже в инвентарь.
        if let Some(slots) = stores.0.remove(&p.key) {
            for st in slots.iter().flatten() {
                gain.write(Gain { item: st.item, count: st.count, at: centre, wear: st.wear, mods: Some(st.mods) });
            }
        }
        // Сундук из вагонетки опускается на пол.
        if p.kind == PropKind::ChestCart {
            for (mut c, mut ctf) in &mut chests {
                if c.item == Item::Chest && ctf.translation.xz().distance(tf.translation.xz()) < 0.8 && ctf.translation.y > tf.translation.y + 0.1 {
                    crate::craft::lower(&mut obstacles, &mut c, &mut ctf, tf.translation.y);
                }
            }
        }
        if placed.list.remove(&p.key).is_none() {
            broken.0.insert(p.key);
        }
        collide::set_prop(p.key, None);
        commands.entity(e).despawn();
    }
}

// ---------- вещи, поставленные игроком ----------

/// Ключи поставленных игроком: старший бит.
const PLACED: u64 = 1 << 63;

/// Поставленные игроком вещи (сохраняются): ключ → (вид, точка на полу, поворот).
#[derive(Resource, Default)]
pub struct PlacedProps {
    pub list: std::collections::HashMap<u64, (PropKind, Vec3, f32)>,
    next: u64,
    /// Сущности уже стоят в мире (после загрузки — заново).
    shown: bool,
}

/// Меш вида вещи и её материал (для поставленных игроком).
#[derive(Resource, Default)]
pub struct PropAssets {
    meshes: std::collections::HashMap<PropKind, (Handle<Mesh>, Vec3)>,
    mat: Option<Handle<super::StructureMat>>,
}

/// Под кроватью трава не растёт: её место вырезается из травы (и после загрузки сохранения).
pub fn bed_grass(
    placed: Res<PlacedProps>,
    mut cuts: ResMut<crate::nature::GrassCuts>,
    mut regrow: MessageWriter<crate::nature::RegrowGrass>,
) {
    if !placed.is_changed() {
        return;
    }
    let mut chunks = Vec::new();
    for (kind, at, _) in placed.list.values() {
        if *kind != PropKind::Bed || at.y < crate::camp::mine::MINE_TOP {
            continue;
        }
        // Кровать 1 x 2 м: круг 1,25 м закрывает её целиком.
        let cut = at.xz().extend(1.25);
        let ch = crate::nature::grass_chunk_of(*at);
        let list = cuts.0.entry(ch).or_default();
        if !list.iter().any(|c| c.distance(cut) < 0.05) {
            for d in [Vec3::new(-1.3, 0.0, -1.3), Vec3::new(1.3, 0.0, -1.3), Vec3::new(-1.3, 0.0, 1.3), Vec3::new(1.3, 0.0, 1.3)] {
                let c = crate::nature::grass_chunk_of(*at + d);
                if c != ch {
                    cuts.0.entry(c).or_default().push(cut);
                    chunks.push(c);
                }
            }
            cuts.0.entry(ch).or_default().push(cut);
            chunks.push(ch);
        }
    }
    if !chunks.is_empty() {
        chunks.sort_by_key(|c| (c.x, c.y));
        chunks.dedup();
        regrow.write(crate::nature::RegrowGrass(chunks));
    }
}

fn kind_of(item: Item) -> Option<PropKind> {
    match item {
        Item::Barrel => Some(PropKind::Barrel),
        Item::Tent => Some(PropKind::Tent),
        Item::Minecart => Some(PropKind::Cart),
        Item::ChestCart => Some(PropKind::ChestCart),
        Item::Bed => Some(PropKind::Bed),
        _ => None,
    }
}

fn spec_of(kind: PropKind) -> PropSpec {
    PropSpec {
        kind,
        at: Vec3::ZERO,
        yaw: 0.0,
        size: if kind == PropKind::Barrel { Vec3::new(0.0, 0.95, 0.0) } else { Vec3::ZERO },
        ore: None,
        track: None,
    }
}

/// Ближайшая точка колеи вагонеток постройки (в пределах 1,2 м): поставленная вагонетка встаёт на рельсы.
fn snap_track(at: Vec3, carts: &Query<&Prop>) -> Option<Track> {
    let mut best: Option<(f32, Vec<Vec3>, f32)> = None;
    for p in carts {
        let Some(t) = &p.track else { continue };
        for i in 1..t.pts.len() {
            let (a, b) = (t.pts[i - 1], t.pts[i]);
            let ab = b - a;
            let k = ((at - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let q = a + ab * k;
            let d = q.xz().distance(at.xz()) + (q.y - at.y).abs();
            if d < 1.2 && best.as_ref().is_none_or(|b| d < b.0) {
                best = Some((d, t.pts.clone(), t.at[i - 1] + ab.length() * k));
            }
        }
    }
    // Рельсы шахты лагеря: на них тоже можно поставить вагонетку.
    for pts in crate::camp::mine::rail_lines() {
        for i in 1..pts.len() {
            let (a, b) = (pts[i - 1], pts[i]);
            let ab = b - a;
            let k = ((at - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let q = a + ab * k;
            let d = q.xz().distance(at.xz()) + (q.y - at.y).abs();
            if d < 1.2 && best.as_ref().is_none_or(|b| d < b.0) {
                let s = pts.windows(2).take(i - 1).map(|w| w[0].distance(w[1])).sum::<f32>() + ab.length() * k;
                best = Some((d, pts.clone(), s));
            }
        }
    }
    best.map(|(_, pts, s)| {
        let mut t = Track::new(pts);
        t.s = s;
        t
    })
}

#[allow(clippy::too_many_arguments)]
fn spawn_one(commands: &mut Commands, (assets, meshes, smats, stores): (&mut PropAssets, &mut Assets<Mesh>, &mut Assets<super::StructureMat>, &mut BarrelStores), key: u64, kind: PropKind, at: Vec3, yaw: f32, carts: &Query<&Prop>) {
    let (mesh, half) = assets
        .meshes
        .entry(kind)
        .or_insert_with(|| {
            let (g, half) = super::models::prop_geo(&spec_of(kind), 0x5EED ^ kind as u64);
            (meshes.add(g.build()), half)
        })
        .clone();
    let mat = assets.mat.get_or_insert_with(|| super::new_material(smats)).clone();
    let track = if matches!(kind, PropKind::Cart | PropKind::ChestCart) { snap_track(at, carts) } else { None };
    let (at, yaw) = match &track {
        Some(t) => {
            let (p, dir) = t.sample(t.s);
            (p, dir.x.atan2(dir.z))
        }
        None => (at, yaw),
    };
    let prop = Prop { key, kind, hp: max_hp(kind), half, yaw, vel: Vec2::ZERO, shake: 0.0, track, fallen: false, site: None };
    collide::set_prop(key, Some(world_box(&prop, at)));
    let mut ec = commands.spawn((Mesh3d(mesh), MeshMaterial3d(mat), Transform::from_translation(at).with_rotation(Quat::from_rotation_y(yaw)), prop));
    if has_store(kind) {
        ec.insert(barrel_store(stores, key, false, kind));
    }
}

/// После загрузки и в новом мире: поставленные игроком вещи — заново.
#[allow(clippy::too_many_arguments)]
pub fn show_placed(
    mut commands: Commands,
    mut placed: ResMut<PlacedProps>,
    mut assets: ResMut<PropAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut smats: ResMut<Assets<super::StructureMat>>,
    old: Query<(Entity, &Prop)>,
    carts: Query<&Prop>,
    mut stores: ResMut<BarrelStores>,
) {
    if placed.shown {
        return;
    }
    placed.shown = true;
    for (e, p) in &old {
        if p.key & PLACED != 0 {
            collide::set_prop(p.key, None);
            commands.entity(e).despawn();
        }
    }
    let list: Vec<_> = placed.list.iter().map(|(k, v)| (*k, *v)).collect();
    for (k, (kind, at, yaw)) in list {
        spawn_one(&mut commands, (&mut assets, &mut meshes, &mut smats, &mut stores), k, kind, at, yaw, &carts);
    }
}

/// ПКМ с бочкой, палаткой или вагонеткой в руке: поставить на землю перед собой.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::type_complexity)]
pub fn place(
    mut commands: Commands,
    mouse: Res<ButtonInput<MouseButton>>,
    captured: Res<crate::player::MouseCaptured>,
    ui: Res<crate::inventory::InventoryUi>,
    chat: Res<crate::chat::ChatState>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut inv: ResMut<crate::inventory::Inventory>,
    mut notice: ResMut<Notice>,
    (mut placed, mut assets, mut meshes, mut smats): (ResMut<PlacedProps>, ResMut<PropAssets>, ResMut<Assets<Mesh>>, ResMut<Assets<super::StructureMat>>),
    carts: Query<&Prop>,
    mut stores: ResMut<BarrelStores>,
    rules: Res<crate::rules::Rules>,
) {
    if !mouse.just_pressed(MouseButton::Right) || !captured.0 || ui.open || chat.open {
        return;
    }
    let Some(kind) = inv.held().and_then(kind_of) else { return };
    let Ok(cam) = camera.single() else { return };
    let (o, dir) = (cam.translation(), cam.forward().as_vec3());
    let mut at = None;
    let mut t = 0.5;
    while t < 4.5 {
        let q = o + dir * t;
        if q.y < crate::camp::mine::ground(q) {
            at = Some(q);
            break;
        }
        t += 0.05;
    }
    let flat = dir.with_y(0.0).normalize_or(Vec3::NEG_Z);
    let mut at = at.unwrap_or(o + flat * 2.2);
    let reach = match kind {
        PropKind::Tent => 2.0,
        PropKind::Bed => 1.6,
        _ => 1.1,
    };
    if (at - o).with_y(0.0).length() < reach {
        at = o.with_y(at.y) + flat * reach;
    }
    let on_rails = matches!(kind, PropKind::Cart | PropKind::ChestCart);
    if on_rails && snap_track(at, &carts).is_none() {
        notice.0 = Some("Вагонетку — только на рельсы".into());
        return;
    }
    let ground = crate::camp::mine::ground(at);
    if o.y > crate::camp::mine::MINE_TOP && ground < crate::water::WATER_Y + 0.05 {
        notice.0 = Some("Только на суше".into());
        return;
    }
    let at = at.with_y(ground - 0.03);
    let to = (o - at).with_y(0.0);
    // Палатка входом к игроку, кровать изголовьем от него.
    let yaw = to.x.atan2(to.z) + if matches!(kind, PropKind::Tent | PropKind::Bed) { std::f32::consts::PI } else { 0.0 };
    // Место свободно от построек и других вещей.
    let (_, half) = assets.meshes.get(&kind).cloned().unwrap_or_else(|| (Handle::default(), Vec3::new(0.6, 0.6, 0.8)));
    let r = half.x.max(half.z) * 0.8;
    if collide::overlaps(at - Vec3::new(r, -0.15, r), at + Vec3::new(r, 1.0, r), u64::MAX) && !(on_rails && snap_track(at, &carts).is_some()) {
        notice.0 = Some("Здесь мешает другая вещь".into());
        return;
    }
    let slot = inv.selected;
    if !rules.creative() && !inv.use_one(slot) {
        return;
    }
    placed.next += 1;
    let key = PLACED | placed.next;
    placed.list.insert(key, (kind, at, yaw));
    spawn_one(&mut commands, (&mut assets, &mut meshes, &mut smats, &mut stores), key, kind, at, yaw, &carts);
}

/// Тяжёлый брошенный предмет толкает бочку; бочка катится и тормозит, у стен отскакивает.
pub fn push(time: Res<Time>, mut placed: ResMut<PlacedProps>, mut props: Query<(&mut Prop, &mut Transform)>, mut items: Query<(&mut ItemBody, &Transform, &Dropped), Without<Prop>>) {
    let dt = time.delta_secs().min(1.0 / 30.0);
    for (mut p, mut tf) in &mut props {
        if p.kind != PropKind::Barrel {
            continue;
        }
        let r = p.half.x;
        for (mut b, itf, d) in &mut items {
            let mass = d.stack.item.mass() * d.stack.count.min(8) as f32;
            let v = b.vel.xz();
            let rel = itf.translation - tf.translation;
            if mass < 1.5 || v.length() < 2.5 || b.held || rel.y < -0.2 || rel.y > p.half.y * 2.0 + 0.2 || rel.xz().length() > r + b.radius + 0.05 {
                continue;
            }
            p.vel += v * (mass / 25.0).min(1.2);
            p.shake = p.shake.max(0.5);
            b.vel = Vec3::new(-v.x * 0.25, b.vel.y.max(0.5), -v.y * 0.25);
        }
        if p.vel.length_squared() < 1e-4 {
            p.vel = Vec2::ZERO;
            continue;
        }
        let to = tf.translation + Vec3::new(p.vel.x, 0.0, p.vel.y) * dt;
        let (lo, hi) = world_box(&p, to);
        let in_mine = p.site.is_some_and(|s| to.y < s.level - 1.0 && !sites::mine_walkable(&s, s.to_local(to.xz()), r));
        if in_mine || collide::overlaps(lo + Vec3::Y * 0.1, hi, p.key) {
            p.vel *= -0.3;
            continue;
        }
        tf.translation = to;
        p.vel *= (-2.2 * dt).exp();
        collide::set_prop(p.key, Some((lo, hi)));
        if let Some(rec) = placed.list.get_mut(&p.key) {
            rec.1 = to;
        }
    }
}

/// Покачивание после удара или толчка.
pub fn wobble(time: Res<Time>, mut q: Query<(&mut Prop, &mut Transform)>) {
    let dt = time.delta_secs();
    for (mut p, mut tf) in &mut q {
        if p.shake <= 0.0 {
            continue;
        }
        p.shake = (p.shake - dt * 3.0).max(0.0);
        let a = (p.shake * 30.0).sin() * p.shake * 0.06;
        tf.rotation = Quat::from_rotation_y(p.yaw) * Quat::from_rotation_z(a);
    }
}

fn kind_id(k: PropKind) -> &'static str {
    match k {
        PropKind::Barrel => "barrel",
        PropKind::Tent => "tent",
        PropKind::Bed => "bed",
        PropKind::ChestCart => "chestcart",
        _ => "cart",
    }
}

pub fn save_lines(world: &World) -> Vec<String> {
    let mut v: Vec<u64> = world.resource::<BrokenProps>().0.iter().copied().collect();
    v.sort_unstable();
    let mut out: Vec<String> = v.into_iter().map(|k| format!("propgone {k}")).collect();
    if let Some((b, (at, key))) = world.get_resource::<BedSpawn>().and_then(|b| Some((b, b.0?))) {
        let me = b.1.map_or(String::new(), |p| format!(" {} {} {}", p.x, p.y, p.z));
        out.push(format!("bedspawn {} {} {} {}{me}", at.x, at.y, at.z, key));
    }
    let placed = world.resource::<PlacedProps>();
    let mut keys: Vec<&u64> = placed.list.keys().collect();
    keys.sort_unstable();
    for k in keys {
        let (kind, at, yaw) = placed.list[k];
        out.push(format!("propplaced {} {} {} {} {} {}", k & !PLACED, kind_id(kind), at.x, at.y, at.z, yaw));
    }
    let stores = world.resource::<BarrelStores>();
    let mut keys: Vec<&u64> = stores.0.keys().collect();
    keys.sort_unstable();
    for k in keys {
        for (i, st) in stores.0[k].iter().enumerate() {
            match st {
                Some(st) => out.push(format!("propstore {k} {i} {}", crate::save::stack_text(st))),
                // Пустая бочка тоже помнится (иначе снова наполнится лутом).
                None if i == 0 && stores.0[k].iter().all(|s| s.is_none()) => out.push(format!("propstore {k} empty")),
                None => {}
            }
        }
    }
    out
}

pub fn load(world: &mut World, lines: &[String]) {
    world.resource_mut::<BrokenProps>().0 = lines.iter().filter_map(|l| l.trim().strip_prefix("propgone ")).filter_map(|v| v.trim().parse().ok()).collect();
    load_stores(world, lines);
    let spot = lines.iter().filter_map(|l| l.trim().strip_prefix("bedspawn ")).find_map(|r| {
        let f: Vec<&str> = r.split_whitespace().collect();
        let n: Vec<f32> = f.iter().take(3).filter_map(|x| x.parse().ok()).collect();
        // Дальше, с 0.9.6.2, — где стоял игрок.
        let me: Vec<f32> = f.iter().skip(4).filter_map(|x| x.parse().ok()).collect();
        let me = (me.len() == 3).then(|| Vec3::new(me[0], me[1], me[2]));
        (n.len() == 3).then(|| (Vec3::new(n[0], n[1], n[2]), f.get(3).and_then(|k| k.parse().ok()).unwrap_or(0), me))
    });
    world.insert_resource(BedSpawn(spot.map(|s| (s.0, s.1)), spot.and_then(|s| s.2)));
    let mut placed = world.resource_mut::<PlacedProps>();
    placed.list.clear();
    placed.next = 0;
    placed.shown = false;
    for l in lines {
        let Some(rest) = l.trim().strip_prefix("propplaced ") else { continue };
        let f: Vec<&str> = rest.split_whitespace().collect();
        if f.len() != 6 {
            continue;
        }
        let kind = match f[1] {
            "barrel" => PropKind::Barrel,
            "tent" => PropKind::Tent,
            "bed" => PropKind::Bed,
            "chestcart" => PropKind::ChestCart,
            _ => PropKind::Cart,
        };
        let n: Vec<f32> = f[2..].iter().filter_map(|x| x.parse().ok()).collect();
        let (Ok(id), true) = (f[0].parse::<u64>(), n.len() == 4) else { continue };
        placed.next = placed.next.max(id);
        placed.list.insert(PLACED | id, (kind, Vec3::new(n[0], n[1], n[2]), n[3]));
    }
}

fn load_stores(world: &mut World, lines: &[String]) {
    let mut map = std::collections::HashMap::new();
    for l in lines {
        let Some(rest) = l.trim().strip_prefix("propstore ") else { continue };
        let w: Vec<&str> = rest.split_whitespace().collect();
        let Some(Ok(k)) = w.first().map(|x| x.parse::<u64>()) else { continue };
        let slots = map.entry(k).or_insert([None; crate::inventory::CHEST_SLOTS]);
        if let (Some(Ok(i)), Some(st)) = (w.get(1).map(|x| x.parse::<usize>()), crate::save::stack_from(w.get(2..).unwrap_or(&[])))
            && i < crate::inventory::CHEST_SLOTS
        {
            slots[i] = Some(st);
        }
    }
    world.resource_mut::<BarrelStores>().0 = map;
}

/// Новый мир: поставленных вещей нет.
pub fn reset(world: &mut World) {
    world.resource_mut::<BarrelStores>().0.clear();
    world.insert_resource(BedSpawn::default());
    let mut placed = world.resource_mut::<PlacedProps>();
    placed.list.clear();
    placed.next = 0;
    placed.shown = false;
}

/// Модели для просмотра (`model_sheet`).
#[cfg(test)]
pub fn sheet() -> Vec<(String, super::geo::Geo)> {
    use PropKind as P;
    [P::Barrel, P::Crate, P::Cart, P::ChestCart, P::Tent, P::Bed]
        .into_iter()
        .map(|k| {
            let mut s = spec_of(k);
            if k == P::Crate {
                s.size = Vec3::splat(0.35);
            }
            (format!("вещь {k:?}"), super::models::prop_geo(&s, 7).0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_samples_along_its_length() {
        let t = Track::new(vec![Vec3::ZERO, Vec3::new(0.0, 0.0, 4.0), Vec3::new(3.0, 0.0, 4.0)]);
        assert!((t.total() - 7.0).abs() < 1e-4);
        let (p, d) = t.sample(5.0);
        assert!(p.distance(Vec3::new(1.0, 0.0, 4.0)) < 1e-3 && d.x > 0.9, "{p} {d}");
        assert_eq!(t.sample(-1.0).0, Vec3::ZERO);
        assert_eq!(t.sample(99.0).0, Vec3::new(3.0, 0.0, 4.0));
    }

    #[test]
    fn bed_spawn_survives_save_and_load() {
        let mut app = App::new();
        app.init_resource::<BrokenProps>().init_resource::<PlacedProps>().init_resource::<BarrelStores>();
        app.insert_resource(BedSpawn(Some((Vec3::new(3.5, 20.25, -7.0), PLACED | 4)), Some(Vec3::new(4.5, 20.25, -7.5))));
        let lines = save_lines(app.world());
        app.insert_resource(BedSpawn::default());
        load(app.world_mut(), &lines);
        assert_eq!(app.world().resource::<BedSpawn>().0, Some((Vec3::new(3.5, 20.25, -7.0), PLACED | 4)));
        assert_eq!(app.world().resource::<BedSpawn>().1, Some(Vec3::new(4.5, 20.25, -7.5)));
        reset(app.world_mut());
        assert!(app.world().resource::<BedSpawn>().0.is_none());
    }

    #[test]
    fn placed_props_survive_save_and_load() {
        let mut app = App::new();
        app.init_resource::<BrokenProps>().init_resource::<PlacedProps>().init_resource::<BarrelStores>().init_resource::<BedSpawn>();
        {
            let mut slots = [None; crate::inventory::CHEST_SLOTS];
            slots[4] = Some(crate::inventory::Stack::new(Item::Bread, 3));
            app.world_mut().resource_mut::<BarrelStores>().0.insert(key(4, 1), slots);
            app.world_mut().resource_mut::<BarrelStores>().0.insert(key(4, 5), [None; crate::inventory::CHEST_SLOTS]);
        }
        {
            let mut p = app.world_mut().resource_mut::<PlacedProps>();
            p.list.insert(PLACED | 3, (PropKind::Tent, Vec3::new(1.5, 20.0, -4.0), 0.5));
            p.list.insert(PLACED | 7, (PropKind::Barrel, Vec3::new(-2.0, 18.5, 3.0), 0.0));
        }
        app.world_mut().resource_mut::<BrokenProps>().0.insert(key(4, 2));
        let lines = save_lines(app.world());
        let mut b = App::new();
        b.init_resource::<BrokenProps>().init_resource::<PlacedProps>().init_resource::<BarrelStores>();
        load(b.world_mut(), &lines);
        let p = b.world().resource::<PlacedProps>();
        assert_eq!(p.list.len(), 2);
        assert_eq!(p.list[&(PLACED | 3)].0, PropKind::Tent);
        assert_eq!(p.next, 7);
        assert!(b.world().resource::<BrokenProps>().0.contains(&key(4, 2)));
        let st = &b.world().resource::<BarrelStores>().0;
        assert_eq!(st[&key(4, 1)][4].map(|s| (s.item, s.count)), Some((Item::Bread, 3)));
        assert!(st[&key(4, 5)].iter().all(|s| s.is_none()), "пустая бочка забылась");
    }

    #[test]
    fn ray_finds_the_box() {
        assert!(ray_box(Vec3::new(0.0, 1.0, -3.0), Vec3::Z, Vec3::new(-0.5, 0.0, -0.5), Vec3::new(0.5, 1.5, 0.5)).is_some_and(|t| (t - 2.5).abs() < 1e-3));
        assert!(ray_box(Vec3::new(2.0, 1.0, -3.0), Vec3::Z, Vec3::new(-0.5, 0.0, -0.5), Vec3::new(0.5, 1.5, 0.5)).is_none());
    }
}

#[cfg(test)]
pub fn spawn_box_for_test(k: u64, b: (Vec3, Vec3)) {
    collide::set_prop(k, Some(b));
}
