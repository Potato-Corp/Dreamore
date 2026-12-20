//! Пчёлы и ульи (Prerelease Part 3, п. 1.3).
//!
//! - Дома пчёл — `BeeHome`: полянки цветов (`nature::flowers`) и ульи на деревьях (`Hive`).
//!   Игрок ближе `SWARM_NEAR` — у дома появляется рой из 3–4 пчёл (`Swarmed`), дальше `SWARM_FAR` — пропадает.
//!   Пчёлы в сохранение не пишутся.
//! - Ульи: у пальмы или клёна из мира (`nature::Solid` с `PlanIdx`) с шансом по ключу дерева (`hive_roll`):
//!   одно и то же дерево всегда с ульем или без. Улей висит на боку ствола. Рой улья кружит у улья
//!   и над цветами ближе `HIVE_FLOWERS`.
//! - Дерево исчезло (срублено, упало) рядом с игроком — улей падает (`HiveFall`) и разбивается о землю:
//!   обломки, глухой удар, остаётся разбитый улей (`Wreck`). Пчёлы роя злятся (`Mood::Angry`), летят
//!   к игроку, каждая жалит один раз (`STING` урона, `DamageCause::Bee`) и улетает (`Spent`).
//!   Срубленное дерево не возвращается, поэтому и улья на нём больше нет.
//! - Ушёл от места дальше `INCIDENT_FAR` — разбитый улей и злые пчёлы пропадают: вернёшься — ничего.
//! - Пчёл нельзя ударить: они крошечные и всё время в движении.
//! - Сеть (`net::sync_critters`): хост ведёт рои у всех игроков рядом со своими домами (дома — из чанков, а
//!   чанки у хоста грузятся только вокруг него), злые пчёлы летят к ближайшему игроку. У гостя пчёлы хоста
//!   (`NetCritter`) не летают сами: положение пишет сеть, `puppet` берёт настроение (`NetAnim`), а укус гостю
//!   засчитывает `net_sting` у самого гостя. Дома далеко от хоста (дальше `HOST_OWNS`) гость ведёт сам, как
//!   без сети: такие рои видны только ему. Улей висит на дереве по ключу плана, а рубка общая (`world_sync`),
//!   поэтому падает он у всех сам; злых пчёл из него у гостя рядом с хостом выпускает хост.
//! - `/bees` — полянка с роем перед игроком; `/bees hive` — улей на ближайшее дерево; `/bees drop` — уронить
//!   ближайший улей.

use crate::mining::debris::{Burst, DebrisAssets, Rng as DebrisRng};
use crate::nature::models::Rng;
use crate::nature::{Body, Kind as TreeKind, PlanIdx, Solid};
use super::{Look, NetAnim, NetCritter, NetKind, NetSpawn, Shared};
use crate::player::{Player, PlayerCamera};
use crate::structures::geo::{Geo, Rgb, mix, shade};
use crate::survival::{Damage, DamageCause};
use crate::world::terrain;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

// ---------- Числа ----------

/// Шанс улья на пальме и на клёне.
/// Своих роёв у полянок нет (пчёлы — только где улей, правки 2026-12-12c), поэтому ульев больше.
const HIVE_CHANCE_PALM: f32 = 0.12;
const HIVE_CHANCE_MAPLE: f32 = 0.24;
/// Рой появляется ближе, пропадает дальше, м.
const SWARM_NEAR: f32 = 40.0;
const SWARM_FAR: f32 = 60.0;
/// Пчёлы улья летают и к цветам не дальше, м.
const HIVE_FLOWERS: f32 = 20.0;
/// Падение улья: если дерево пропало дальше — улей просто исчезает (выгрузка чанка, дерево вдали).
const FALL_NEAR: f32 = 50.0;
/// Урон одного укуса (здоровье 100).
pub const STING: f32 = 6.0;
/// Злая пчела летит, м/с; через столько секунд сдаётся.
const ANGRY_SPEED: f32 = 5.2;
const ANGRY_SECS: f32 = 25.0;
/// Укус, когда пчела ближе к глазам игрока, м.
const STING_REACH: f32 = 0.55;
/// Игрок дальше от разбитого улья — всё пропадает.
const INCIDENT_FAR: f32 = 40.0;
/// Пчела крупнее настоящей, иначе на пиксельном экране не видно (как хомячки).
const BEE_SCALE: f32 = 2.8;
/// Улей: верх (точка крепления) в нуле, высота модели.
const HIVE_H: f32 = 0.44;
/// Гость: дома ближе этого к хосту ведёт хост (его рой придёт по сети), м.
const HOST_OWNS: f32 = SWARM_FAR + 10.0;
/// Глаза над ступнями других игроков (для злых пчёл хоста), м.
const EYES: f32 = 1.6;

// ---------- Дом ----------

/// Дом роя: точки, над которыми кружат пчёлы (`spots`, в мире), есть ли рой (`bees`), улей ли это.
#[derive(Component, Clone, Debug)]
pub struct BeeHome {
    pub spots: Vec<Vec3>,
    pub bees: bool,
    pub hive: bool,
}

/// Улей на дереве `tree`.
#[derive(Component, Debug)]
pub struct Hive {
    pub tree: Entity,
}

/// Когда из улья брали мёд (зерно мира, номер дерева → секунды игры) и улей под прицелом с бутылочкой.
/// У каждого игрока свой счёт, в сохранение не пишется.
#[derive(Resource, Default)]
pub struct Honey {
    taken: std::collections::HashMap<(u32, u64), f32>,
    pub aim: Option<Entity>,
}

/// Улей снова полон через столько секунд; докуда достаёт бутылочка, м.
const HONEY_SECS: f32 = 600.0;
const HONEY_REACH: f32 = 4.0;

impl Honey {
    fn left(&self, key: (u32, u64), now: f32) -> f32 {
        self.taken.get(&key).map_or(0.0, |t| (t + HONEY_SECS - now).max(0.0))
    }
}

/// Улей под прицелом, когда в руке пустая бутылочка.
fn honey_aim(
    inv: Res<crate::inventory::Inventory>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    hives: Query<(Entity, &Transform), (With<Hive>, Without<HiveFall>)>,
    mut honey: ResMut<Honey>,
    mut interact: ResMut<crate::drops::Interact>,
) {
    let mut best: Option<(Entity, f32, Vec3)> = None;
    if inv.held() == Some(crate::inventory::Item::Bottle)
        && let Ok(cam) = cam.single()
    {
        let (o, dir) = (cam.translation(), cam.forward().as_vec3());
        for (e, tf) in &hives {
            let c = tf.translation - Vec3::Y * HIVE_H * 0.5;
            let t = (c - o).dot(dir);
            if t > 0.0 && t < HONEY_REACH && (o + dir * t).distance(c) < 0.32 && best.is_none_or(|b| t < b.1) {
                best = Some((e, t, c));
            }
        }
    }
    let aim = best.map(|b| b.0);
    if honey.aim != aim {
        honey.aim = aim;
    }
    if let Some((e, t, c)) = best {
        interact.offer_at(e, t, "[ПКМ] Собрать мёд".into(), c);
    }
}

/// ПКМ бутылочкой по улью — мёд. Пчёлы не злятся.
#[allow(clippy::too_many_arguments)]
fn honey_take(
    mouse: Res<ButtonInput<MouseButton>>,
    (captured, ui, chat, rules): (Res<crate::player::MouseCaptured>, Res<crate::inventory::InventoryUi>, Res<crate::chat::ChatState>, Res<crate::rules::Rules>),
    time: Res<Time>,
    (hives, trees): (Query<(&Hive, &Transform)>, Query<&PlanIdx>),
    mut honey: ResMut<Honey>,
    mut inv: ResMut<crate::inventory::Inventory>,
    mut gain: MessageWriter<crate::inventory::Gain>,
    mut notice: ResMut<crate::inventory::Notice>,
) {
    if !mouse.just_pressed(MouseButton::Right) || !captured.0 || ui.open || chat.open || rules.spectator() {
        return;
    }
    let Some((hive, tf)) = honey.aim.and_then(|e| hives.get(e).ok()) else { return };
    let key = (terrain::world_seed(), trees.get(hive.tree).map_or(hive.tree.to_bits(), |i| i.0));
    let (now, at) = (time.elapsed_secs(), tf.translation - Vec3::Y * HIVE_H * 0.5);
    let left = honey.left(key, now);
    if left > 0.0 {
        notice.0 = Some(format!("Мёд наберётся через {} мин", (left / 60.0).ceil() as u32));
        return;
    }
    let hand = inv.selected;
    if inv.use_one(hand) {
        honey.taken.insert(key, now);
        crate::sound::play_at(crate::sound::SfxId::Pickup, at);
        gain.write(crate::inventory::Gain { item: crate::inventory::Item::HoneyBottle, count: 1, at, wear: 0, mods: None });
    }
}

/// Ульи, сбитые броском: на эти деревья (зерно мира, номер) новый не вешается, пока игра запущена.
#[derive(Resource, Default)]
struct Knocked(std::collections::HashSet<(u32, u64)>);

/// Улей падает.
#[derive(Component, Debug)]
struct HiveFall {
    vel: Vec3,
    spin: Vec3,
}

/// Разбитый улей на земле: место происшествия.
#[derive(Component, Debug)]
struct Wreck;

/// У дома сейчас есть рой.
#[derive(Component, Debug)]
struct Swarmed;

/// Есть ли улей на дереве с этим ключом плана (одинаково при каждой загрузке).
pub fn hive_roll(key: u64, maple: bool) -> bool {
    let mut z = key ^ 0x0B33_5EED_u64 ^ (terrain::world_seed() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let r = (z >> 40) as f32 / (1u64 << 24) as f32;
    r < if maple { HIVE_CHANCE_MAPLE } else { HIVE_CHANCE_PALM }
}

/// Где висит улей на стволе: точка крепления (верх улья) и направление от ствола.
pub fn hive_place(base: Vec3, body: &Body, key: u64) -> Option<(Vec3, Vec3)> {
    let Body::Trunk { height, .. } = *body else { return None };
    let mut rng = Rng::new(key ^ 0x41_5E);
    let y = base.y + height * rng.range(0.5, 0.65);
    let (c, r) = body.trunk_at(base, y)?;
    let out = Vec2::from_angle(rng.range(0.0, TAU));
    let out = Vec3::new(out.x, 0.0, out.y);
    Some((c + out * (r + 0.17) + Vec3::Y * 0.06, out))
}

// ---------- Модели ----------

fn ellipsoid(g: &mut Geo, c: Vec3, r: Vec3, (nu, nv): (usize, usize), col: impl Fn(Vec3) -> Rgb) {
    g.surface(nu, nv, true, |u, v| {
        let th = u * TAU;
        let ph = (v - 0.5) * PI;
        let d = Vec3::new(ph.cos() * th.cos(), ph.sin(), ph.cos() * th.sin());
        (c + d * r, shade(col(d), 0.88 + 0.12 * d.y))
    });
}

fn geo() -> Geo {
    let mut g = Geo::default();
    g.kind = Some(8);
    g
}

const YELLOW: Rgb = [0.98, 0.74, 0.10];
const BLACK: Rgb = [0.07, 0.05, 0.04];
const FUZZ: Rgb = [0.64, 0.46, 0.18];
const WING: Rgb = [0.86, 0.91, 0.96];

/// Пчела носом в −Z, ~5 см: полосатое брюшко, пушистая грудь, голова с глазами.
fn bee_geo() -> Geo {
    let mut g = geo();
    ellipsoid(&mut g, Vec3::new(0.0, -0.002, 0.013), Vec3::new(0.0115, 0.0105, 0.018), (12, 9), |d| {
        // Полосы поперёк, кончик чёрный.
        let band = ((d.z + 1.0) * 2.6).fract() < 0.5;
        if d.z > 0.8 { BLACK } else if band { YELLOW } else { BLACK }
    });
    ellipsoid(&mut g, Vec3::new(0.0, 0.002, -0.008), Vec3::splat(0.009), (10, 8), |d| mix(FUZZ, YELLOW, (d.y * 0.5 + 0.5) * 0.4));
    ellipsoid(&mut g, Vec3::new(0.0, 0.0, -0.021), Vec3::new(0.0072, 0.0068, 0.0062), (9, 7), |_| BLACK);
    for s in [-1.0f32, 1.0] {
        ellipsoid(&mut g, Vec3::new(s * 0.0045, 0.002, -0.024), Vec3::new(0.0025, 0.0035, 0.0025), (6, 5), |_| [0.02, 0.02, 0.03]);
        // Усики.
        g.tube(Vec3::new(s * 0.002, 0.005, -0.026), Vec3::new(s * 0.006, 0.012, -0.033), 0.0009, 0.0007, 4, BLACK, None);
    }
    g
}

/// Крыло в осях своего крепления: тянется вбок по +X.
fn wing_geo() -> Geo {
    let mut g = geo();
    ellipsoid(&mut g, Vec3::new(0.012, 0.0, 0.003), Vec3::new(0.013, 0.0008, 0.0065), (8, 5), |_| WING);
    g
}

/// Улей: капля из соломенных колец, верх в нуле, леток смотрит в +Z.
fn hive_geo() -> Geo {
    let mut g = geo();
    let prof: Vec<(f32, f32)> = [(0.0, 0.0), (0.07, 0.015), (0.13, 0.06), (0.175, 0.13), (0.195, 0.21), (0.19, 0.28), (0.165, 0.34), (0.12, 0.39), (0.06, 0.425), (0.0, HIVE_H)]
        .iter()
        .map(|&(r, y)| (r, y - HIVE_H))
        .collect();
    let light: Rgb = [0.80, 0.60, 0.31];
    let dark: Rgb = [0.62, 0.44, 0.20];
    g.lathe(Vec3::ZERO, &prof, 18, |k| if k % 2 == 0 { light } else { dark });
    // Выпуклые валики между кольцами.
    for (k, &(r, y)) in prof.iter().enumerate().skip(2).take(5) {
        let ring = Transform::from_translation(Vec3::Y * y);
        g.at(ring, |g| {
            g.lathe(Vec3::ZERO, &[(r * 0.98, -0.008), (r + 0.012, 0.0), (r * 0.98, 0.008)], 18, |_| if k % 2 == 0 { dark } else { light });
        });
    }
    // Леток.
    ellipsoid(&mut g, Vec3::new(0.0, -0.33, 0.165), Vec3::new(0.035, 0.024, 0.02), (8, 6), |_| [0.10, 0.06, 0.03]);
    g
}

#[derive(Resource)]
struct BeeAssets {
    bee: Handle<Mesh>,
    wing: Handle<Mesh>,
    hive: Handle<Mesh>,
    mat: Handle<StandardMaterial>,
}

#[derive(Resource)]
struct BeeRng(Rng);

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let mat = materials.add(StandardMaterial { perceptual_roughness: 0.8, reflectance: 0.2, double_sided: true, cull_mode: None, ..default() });
    commands.insert_resource(BeeAssets { bee: meshes.add(bee_geo().build()), wing: meshes.add(wing_geo().build()), hive: meshes.add(hive_geo().build()), mat });
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(11, |d| d.as_nanos() as u64);
    commands.insert_resource(BeeRng(Rng::new(seed)));
}

// ---------- Пчела ----------

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mood {
    Calm,
    /// Злая: ждёт `delay` секунд и летит жалить.
    Angry,
    /// Ужалила или сдалась: улетает и пропадает.
    Spent,
    /// Дом пропал: улетает и пропадает.
    Leave,
}

impl Mood {
    /// Порядок для сети (`NetAnim`): только в конец.
    pub const ALL: [Mood; 4] = [Mood::Calm, Mood::Angry, Mood::Spent, Mood::Leave];

    pub fn index(self) -> u8 {
        Mood::ALL.iter().position(|m| *m == self).unwrap_or(0) as u8
    }

    pub fn from_index(i: u8) -> Mood {
        Mood::ALL.get(i as usize).copied().unwrap_or(Mood::Calm)
    }
}

#[derive(Component, Debug)]
pub struct Bee {
    pub home: Entity,
    pub mood: Mood,
    spots: Vec<Vec3>,
    target: Vec3,
    vel: Vec3,
    /// Курс (0 — нос в −Z, как у игрока), скорость вперёд, вертикальная скорость, крен в повороте.
    heading: f32,
    speed: f32,
    vy: f32,
    bank: f32,
    timer: f32,
    t: f32,
    seed: f32,
}

/// Крыло: сторона (−1 левое, 1 правое) и сдвиг фазы взмахов этой пчелы.
#[derive(Component)]
struct Wing(f32, f32);

fn spawn_bee(commands: &mut Commands, a: &BeeAssets, rng: &mut Rng, home: Entity, at: Vec3, spots: Vec<Vec3>, mood: Mood) -> Entity {
    let seed = rng.range(0.0, 50.0);
    build_bee(commands, a, seed, home, at, spots, mood, rng.range(0.0, TAU), rng.range(0.2, 1.2))
}

/// Внешность пчелы для сети: фаза взмахов (`seed` 0..50, 10 бит).
pub fn look_pack(seed: f32) -> u32 {
    ((seed / 50.0).clamp(0.0, 1.0) * 1023.0).round() as u32
}

pub fn look_unpack(look: u32) -> f32 {
    (look & 1023) as f32 / 1023.0 * 50.0
}

#[allow(clippy::too_many_arguments)]
fn build_bee(commands: &mut Commands, a: &BeeAssets, seed: f32, home: Entity, at: Vec3, spots: Vec<Vec3>, mood: Mood, heading: f32, delay: f32) -> Entity {
    let seed = look_unpack(look_pack(seed));
    let bee = Bee {
        home,
        mood,
        target: at,
        spots,
        vel: Vec3::ZERO,
        heading,
        speed: 0.0,
        vy: 0.0,
        bank: 0.0,
        timer: if mood == Mood::Angry { delay } else { 0.0 },
        t: 0.0,
        seed,
    };
    commands
        .spawn((bee, Look(look_pack(seed)), Transform::from_translation(at).with_scale(Vec3::splat(BEE_SCALE)), Visibility::default()))
        .with_children(|p| {
            p.spawn((Mesh3d(a.bee.clone()), MeshMaterial3d(a.mat.clone()), Transform::default(), NotShadowCaster));
            for s in [-1.0f32, 1.0] {
                let tf = Transform::from_translation(Vec3::new(s * 0.004, 0.011, -0.007)).with_scale(Vec3::new(s, 1.0, 1.0));
                p.spawn((Wing(s, seed), Mesh3d(a.wing.clone()), MeshMaterial3d(a.mat.clone()), tf, NotShadowCaster));
            }
        })
        .id()
}

/// Гость: пчела хоста (без дома: сама не летает).
fn net_spawn(mut commands: Commands, mut msgs: MessageReader<NetSpawn>, assets: Res<BeeAssets>) {
    for m in msgs.read().filter(|m| m.kind == NetKind::Bee) {
        let e = build_bee(&mut commands, &assets, look_unpack(m.look), Entity::PLACEHOLDER, m.at, Vec::new(), Mood::Calm, 0.0, 0.0);
        commands.entity(e).insert((NetCritter(m.id), NetAnim::default(), Transform::from_translation(m.at).with_rotation(m.rot).with_scale(Vec3::splat(m.scale))));
    }
}

/// Гость: настроение пчелы хоста (для жужжания и укуса).
#[allow(clippy::type_complexity)]
fn puppet(mut q: Query<(&mut Bee, &NetAnim), (With<NetCritter>, Changed<NetAnim>)>) {
    for (mut b, anim) in &mut q {
        let mood = Mood::from_index(anim.0);
        if b.mood != mood {
            b.mood = mood;
        }
    }
}

/// Гость: злая пчела хоста долетела до глаз — укус (каждая жалит один раз). Хост в это время уже
/// отправил её прочь, поэтому радиус чуть больше: показ отстаёт.
fn net_sting(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    bees: Query<(&NetCritter, &Bee, &Transform)>,
    mut stung: Local<std::collections::HashSet<u32>>,
    mut damage: MessageWriter<Damage>,
) {
    let Ok(cam) = camera.single() else { return };
    let eyes = cam.translation();
    for (id, b, tf) in &bees {
        if b.mood == Mood::Angry && tf.translation.distance(eyes) < STING_REACH * 1.8 && stung.insert(id.0) {
            damage.write(Damage { amount: STING, cause: DamageCause::Bee });
            info!("пчёлы: укус (пчела хоста #{})", id.0);
            crate::sound::play_at(crate::sound::SfxId::BeeSting, tf.translation);
        }
    }
    if stung.len() > 4096 {
        stung.clear();
    }
}

/// Новая точка кружения: над случайным цветком (или у улья), на 15–40 см выше.
fn pick_target(b: &mut Bee, rng: &mut Rng) {
    if b.spots.is_empty() {
        return;
    }
    let s = b.spots[((rng.next() * b.spots.len() as f32) as usize).min(b.spots.len() - 1)];
    b.target = s + Vec3::new(rng.range(-0.15, 0.15), rng.range(0.15, 0.4), rng.range(-0.15, 0.15));
    b.timer = rng.range(1.2, 3.5);
}

/// Скорость, к которой стремится пчела.
fn want_velocity(b: &Bee, at: Vec3, eyes: Option<Vec3>) -> Vec3 {
    let wob = Vec3::new((b.t * 3.1 + b.seed).sin(), (b.t * 4.3 + b.seed * 1.7).sin() * 0.6, (b.t * 2.7 + b.seed * 0.6).cos());
    match b.mood {
        Mood::Calm => {
            let to = b.target + wob * 0.12 - at;
            to.clamp_length_max(1.6)
        }
        Mood::Angry => match eyes {
            _ if b.timer > 0.0 => Vec3::Y * 0.6 + wob * 0.8,
            Some(e) => (e - Vec3::Y * 0.15 - at).normalize_or_zero() * ANGRY_SPEED + wob * 1.4,
            None => wob,
        },
        Mood::Spent | Mood::Leave => {
            let away = eyes.map_or(Vec3::X, |e| (at - e).with_y(0.0).normalize_or(Vec3::X));
            (away + Vec3::Y * 0.5) * 3.0 + wob * 1.2
        }
    }
}

fn wrap(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

/// Курс по направлению на земле (как `critters::Walker`: 0 — в −Z).
fn heading_of(v: Vec2) -> f32 {
    (-v.x).atan2(-v.y)
}

/// Как быстро разворачивается, рад/с: спокойная плавно, злая резче, но тоже не на месте.
fn turn_rate(mood: Mood) -> f32 {
    if mood == Mood::Angry { 3.2 } else { 2.0 }
}

/// Полёт без рывков: курс поворачивает не быстрее `turn_rate`, скорость и подъём меняются плавно,
/// на развороте пчела сбавляет ход и закладывает вираж (крен). Обновляет `vel`.
pub fn steer(b: &mut Bee, want: Vec3, dt: f32) {
    let flat = want.xz();
    let mut diff = 0.0;
    if flat.length() > 0.05 {
        diff = wrap(heading_of(flat) - b.heading);
        let turn = diff.clamp(-turn_rate(b.mood) * dt, turn_rate(b.mood) * dt);
        b.heading = wrap(b.heading + turn);
        // Крен в сторону поворота, плавно.
        let k = 1.0 - (-4.0 * dt).exp();
        b.bank += ((turn / dt.max(1e-4)) * 0.18 - b.bank).clamp(-2.0, 2.0) * k;
        b.bank = b.bank.clamp(-0.55, 0.55);
    }
    // Летит в ту сторону, куда смотрит: пока не развернулась, ход меньше.
    let face = diff.cos().max(0.2);
    let ks = 1.0 - (-2.2 * dt).exp();
    b.speed += (flat.length() * face - b.speed) * ks;
    let kv = 1.0 - (-2.8 * dt).exp();
    b.vy += (want.y - b.vy) * kv;
    let fwd = Vec2::new(-b.heading.sin(), -b.heading.cos()) * b.speed;
    b.vel = Vec3::new(fwd.x, b.vy, fwd.y);
}

/// Поворот модели: курс, нос чуть вверх при наборе высоты, крен в вираже.
fn bee_rotation(b: &Bee) -> Quat {
    let pitch = (b.vy * 0.35).clamp(-0.4, 0.4);
    Quat::from_rotation_y(b.heading) * Quat::from_rotation_x(pitch) * Quat::from_rotation_z(-b.bank)
}

/// Дом пчелы: полянка, улей или разбитый улей.
type AnyHome = Or<(With<BeeHome>, With<Wreck>)>;
type BeeQuery<'w, 's> = Query<'w, 's, (Entity, &'static mut Bee, &'static mut Transform), Without<NetCritter>>;

/// Полёт, укусы, уход.
#[allow(clippy::too_many_arguments)]
fn fly(
    mut commands: Commands,
    time: Res<Time>,
    mut rng: ResMut<BeeRng>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    shared: Res<Shared>,
    homes: Query<(), AnyHome>,
    mut bees: BeeQuery,
    mut damage: MessageWriter<Damage>,
) {
    let dt = time.delta_secs().min(0.05);
    let mine = camera.single().ok().map(|c| c.translation());
    // Глаза всех игроков: злая летит к ближайшему (у гостя — только к своим).
    let all_eyes: Vec<Vec3> = mine.into_iter().chain(shared.others.iter().filter(|_| !shared.guest).map(|p| *p + Vec3::Y * EYES)).collect();
    let rng = &mut rng.0;
    for (e, mut b, mut tf) in &mut bees {
        let eyes = super::nearest(&all_eyes, tf.translation);
        b.t += dt;
        b.timer -= dt;
        let home_alive = homes.get(b.home).is_ok();
        match b.mood {
            Mood::Calm if !home_alive => {
                b.mood = Mood::Leave;
                b.timer = 6.0;
            }
            Mood::Calm if b.timer <= 0.0 => pick_target(&mut b, rng),
            Mood::Angry | Mood::Spent if !home_alive => {
                commands.entity(e).despawn();
                continue;
            }
            Mood::Angry if b.t > ANGRY_SECS => {
                b.mood = Mood::Spent;
                b.timer = 6.0;
            }
            Mood::Angry if b.timer <= 0.0 && eyes.is_some_and(|c| c.distance(tf.translation) < STING_REACH) => {
                // Ужалила себя — урон здесь; другого игрока — урон засчитает он сам (`net_sting`).
                if eyes == mine {
                    damage.write(Damage { amount: STING, cause: DamageCause::Bee });
                    info!("пчёлы: укус");
                    crate::sound::play_at(crate::sound::SfxId::BeeSting, tf.translation);
                }
                b.mood = Mood::Spent;
                b.timer = 6.0;
            }
            Mood::Spent | Mood::Leave if b.timer <= 0.0 => {
                commands.entity(e).despawn();
                continue;
            }
            _ => {}
        }
        let want = want_velocity(&b, tf.translation, eyes);
        steer(&mut b, want, dt);
        let mut p = tf.translation + b.vel * dt;
        // Не ниже земли.
        let ground = crate::camp::mine::ground(p + Vec3::Y * 0.3);
        if p.y < ground + 0.08 {
            p.y = ground + 0.08;
            b.vy = b.vy.max(0.0);
        }
        tf.translation = p;
        tf.rotation = bee_rotation(&b);
    }
}

/// С какого расстояния слышно спокойную и злую пчелу, м.
const HEAR: f32 = 8.0;
const HEAR_ANGRY: f32 = 13.0;

/// Жужжание: ровная петля, громкость — по ближайшей пчеле (Update 6.2: отдельные короткие звуки в 3,5 м
/// было почти не слышно). Злые слышны дальше и звенят выше.
fn buzz(mut hum: ResMut<crate::sound::Hum>, camera: Query<&GlobalTransform, With<PlayerCamera>>, bees: Query<(&Bee, &Transform)>) {
    let eyes = camera.single().ok().map(GlobalTransform::translation);
    let loudest = eyes.and_then(|eyes| {
        bees.iter()
            .map(|(b, tf)| {
                let angry = b.mood == Mood::Angry;
                let k = (1.0 - tf.translation.distance(eyes) / if angry { HEAR_ANGRY } else { HEAR }).clamp(0.0, 1.0);
                (k * k, angry, tf.translation)
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
    });
    *hum = match loudest {
        Some((level, angry, at)) if level > 0.0 => crate::sound::Hum { level, angry, at: Some(at) },
        _ => default(),
    };
}

/// Пчёл не считают (пауза, меню) — они и не жужжат.
fn hush(mut hum: ResMut<crate::sound::Hum>) {
    if hum.level > 0.0 {
        *hum = default();
    }
}

/// Взмахи крыльев: ~11 раз в секунду (настоящие 200+ на пиксельном экране сливаются в неподвижное пятно),
/// у каждой пчелы своя фаза.
fn flap(time: Res<Time>, mut wings: Query<(&Wing, &mut Transform)>) {
    let t = time.elapsed_secs();
    for (w, mut tf) in &mut wings {
        let a = 0.35 + 0.6 * (t * TAU * 11.0 + w.1).sin();
        tf.rotation = Quat::from_rotation_z(w.0 * a);
    }
}

// ---------- Рои ----------

/// Появление и уход роёв у домов рядом с игроком.
#[allow(clippy::too_many_arguments)]
fn swarms(
    mut commands: Commands,
    time: Res<Time>,
    mut clock: Local<f32>,
    mut rng: ResMut<BeeRng>,
    assets: Res<BeeAssets>,
    shared: Res<Shared>,
    player: Query<&Transform, With<Player>>,
    homes: Query<(Entity, &BeeHome, &Transform, Has<Swarmed>)>,
    bees: Query<(Entity, &Bee), Without<NetCritter>>,
) {
    *clock -= time.delta_secs();
    if *clock > 0.0 {
        return;
    }
    *clock = 0.4;
    let Ok(p) = player.single() else { return };
    // Хост — рои у всех игроков; гость — только у себя (`others` у гостя не считаются).
    let players = if shared.guest { vec![p.translation] } else { shared.players(Some(p.translation)) };
    let rng = &mut rng.0;
    for (e, home, tf, swarmed) in &homes {
        let d = players.iter().map(|p| tf.translation.distance(*p)).fold(f32::MAX, f32::min);
        // Гость: рядом с хостом рой его (придёт по сети), свой убрать.
        let d = if shared.host_near(tf.translation, HOST_OWNS) { f32::MAX } else { d };
        if swarmed && d > SWARM_FAR {
            commands.entity(e).remove::<Swarmed>();
            for (b, bee) in &bees {
                if bee.home == e && bee.mood == Mood::Calm {
                    commands.entity(b).despawn();
                }
            }
        } else if !swarmed && home.bees && d < SWARM_NEAR {
            let spots = if home.hive {
                // У улья: вокруг него и над ближними цветами.
                let mut s: Vec<Vec3> = (0..4).map(|i| tf.translation + Vec3::from((Vec2::from_angle(i as f32 * 1.6) * 0.5, -0.25)).xzy()).collect();
                for (_, h, htf, _) in &homes {
                    if !h.hive && htf.translation.distance(tf.translation) < HIVE_FLOWERS {
                        s.extend(h.spots.iter().copied());
                    }
                }
                s
            } else {
                home.spots.clone()
            };
            if spots.is_empty() {
                continue;
            }
            let n = 3 + (rng.next() < 0.5) as usize;
            for _ in 0..n {
                let s = spots[((rng.next() * spots.len() as f32) as usize).min(spots.len() - 1)];
                let at = s + Vec3::Y * rng.range(0.2, 0.5);
                spawn_bee(&mut commands, &assets, rng, e, at, spots.clone(), Mood::Calm);
            }
            commands.entity(e).insert(Swarmed);
        }
    }
}

// ---------- Ульи ----------

fn spawn_hive(commands: &mut Commands, a: &BeeAssets, tree: Entity, at: Vec3, out: Vec3) {
    commands.spawn((
        Hive { tree },
        BeeHome { spots: Vec::new(), bees: true, hive: true },
        Mesh3d(a.hive.clone()),
        MeshMaterial3d(a.mat.clone()),
        Transform::from_translation(at).with_rotation(Quat::from_rotation_arc(Vec3::Z, out)),
        Visibility::default(),
    ));
}

/// Новые деревья мира: на некоторых висит улей.
fn hang_hives(mut commands: Commands, assets: Res<BeeAssets>, trees: Query<(Entity, &Solid, &Transform, &PlanIdx), Added<Solid>>, knocked: Res<Knocked>) {
    for (e, sd, tf, idx) in &trees {
        if knocked.0.contains(&(terrain::world_seed(), idx.0)) {
            continue;
        }
        if sd.kind != TreeKind::Palm || terrain::biome_at(tf.translation.x, tf.translation.z) == terrain::Biome::Dunes {
            continue;
        }
        if !hive_roll(idx.0, sd.color == crate::nature::MAPLE_COLOR) {
            continue;
        }
        if let Some((at, out)) = hive_place(tf.translation, &sd.body, idx.0) {
            spawn_hive(&mut commands, &assets, e, at, out);
        }
    }
}

/// Дерева больше нет: рядом с игроком улей падает, вдали просто исчезает.
fn drop_hives(
    mut commands: Commands,
    shared: Res<Shared>,
    player: Query<&Transform, With<Player>>,
    trees: Query<(), With<Solid>>,
    hives: Query<(Entity, &Hive, &Transform), Without<HiveFall>>,
) {
    let players = shared.players(player.single().map(|p| p.translation).ok());
    for (e, h, tf) in &hives {
        if trees.get(h.tree).is_ok() {
            continue;
        }
        if players.iter().any(|p| p.distance(tf.translation) < FALL_NEAR) {
            let mut r = Rng::new(e.to_bits());
            commands.entity(e).insert(HiveFall { vel: Vec3::new(r.range(-0.4, 0.4), 0.3, r.range(-0.4, 0.4)), spin: Vec3::new(r.range(-2.0, 2.0), 0.0, r.range(-2.0, 2.0)) });
        } else {
            commands.entity(e).despawn();
        }
    }
}

/// Легче этого предмет улей не сбивает, кг (камень, руда, слиток, инструмент — сбивают).
const KNOCK_MASS: f32 = 2.0;

/// Сильно брошенный тяжёлый предмет сбивает улей.
fn knock(
    mut commands: Commands,
    time: Res<Time>,
    mut items: Query<(&mut crate::item_physics::ItemBody, &Transform, &crate::drops::Dropped)>,
    hives: Query<(Entity, &Hive, &Transform), (Without<HiveFall>, Without<crate::drops::Dropped>)>,
    trees: Query<&PlanIdx>,
    mut knocked: ResMut<Knocked>,
) {
    let dt = time.delta_secs().min(1.0 / 30.0);
    for (mut b, tf, d) in &mut items {
        if b.held || b.resting || b.vel.length_squared() < super::HARD_THROW * super::HARD_THROW || d.stack.item.mass() < KNOCK_MASS {
            continue;
        }
        let step = b.vel * dt;
        let hit = hives.iter().find(|(_, _, h)| super::pass_distance(tf.translation, step, h.translation - Vec3::Y * HIVE_H * 0.5) < HIVE_H * 0.5 + b.radius * 0.8);
        let Some((e, hive, _)) = hit else { continue };
        let push = b.vel * 0.08;
        commands.entity(e).insert(HiveFall { vel: push.with_y(0.4), spin: Vec3::new(push.z, 0.0, -push.x) * 2.0 });
        if let Ok(idx) = trees.get(hive.tree) {
            knocked.0.insert((terrain::world_seed(), idx.0));
        }
        crate::sound::play_at(crate::sound::SfxId::PickWood, tf.translation);
        b.vel = b.vel * -0.2;
    }
}

/// Падение и удар о землю: обломки, разбитый улей, злые пчёлы.
#[allow(clippy::too_many_arguments)]
fn fall(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<BeeAssets>,
    mut rng: ResMut<BeeRng>,
    mut debris: ResMut<DebrisAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut falling: Query<(Entity, &mut HiveFall, &mut Transform)>,
    mut bees: Query<&mut Bee, Without<NetCritter>>,
    shared: Res<Shared>,
) {
    let dt = time.delta_secs().min(0.05);
    for (e, mut f, mut tf) in &mut falling {
        f.vel.y -= 9.8 * dt;
        tf.translation += f.vel * dt;
        let spin = f.spin * dt;
        tf.rotate(Quat::from_euler(EulerRot::XYZ, spin.x, spin.y, spin.z));
        let ground = crate::camp::mine::ground(tf.translation + Vec3::Y * 0.2);
        let bottom = tf.translation.y - HIVE_H * 0.8;
        if bottom > ground {
            continue;
        }
        let at = Vec3::new(tf.translation.x, ground, tf.translation.z);
        let mut drng = DebrisRng(e.to_bits() | 1);
        debris.burst(
            &mut commands,
            &mut materials,
            &mut drng,
            Burst {
                at: at + Vec3::Y * 0.15,
                spread: Vec3::new(0.15, 0.08, 0.15),
                count: 22,
                colors: vec![[0.80, 0.60, 0.31], [0.62, 0.44, 0.20], [0.98, 0.72, 0.18], [0.90, 0.55, 0.08]],
                size: (0.04, 0.11),
                speed: 2.4,
                up: 2.2,
                push: Vec3::ZERO,
                life: 2.5,
            },
        );
        crate::sound::play_at(crate::sound::SfxId::Fall, at);
        info!("пчёлы: улей разбился у {:.1} {:.1} {:.1}", at.x, at.y, at.z);
        let yaw = Rng::new(e.to_bits()).range(0.0, TAU);
        // Разбитый улей лежит на боку, сплющен.
        let wreck = commands
            .spawn((
                Wreck,
                Mesh3d(assets.hive.clone()),
                MeshMaterial3d(assets.mat.clone()),
                Transform::from_translation(at + Vec3::Y * 0.1)
                    .with_rotation(Quat::from_rotation_y(yaw) * Quat::from_rotation_x(1.35))
                    .with_scale(Vec3::new(1.15, 0.75, 0.55)),
                Visibility::default(),
            ))
            .id();
        let mut angry = 0;
        for mut b in &mut bees {
            if b.home == e {
                b.home = wreck;
                b.mood = Mood::Angry;
                b.t = 0.0;
                b.timer = rng.0.range(0.1, 0.8);
                angry += 1;
            }
        }
        // Рой ещё не вылетал — вылетает из обломков. Гость рядом с хостом: злых выпускает хост.
        let n = if shared.host_near(at, HOST_OWNS) { 0 } else { 3 + (rng.0.next() < 0.5) as usize };
        for _ in angry..n {
            let p = at + Vec3::new(rng.0.range(-0.2, 0.2), 0.2, rng.0.range(-0.2, 0.2));
            spawn_bee(&mut commands, &assets, &mut rng.0, wreck, p, Vec::new(), Mood::Angry);
        }
        commands.entity(e).despawn();
    }
}

/// Игрок ушёл от разбитого улья — всё пропадает (злые пчёлы пропадают вместе с ним в `fly`).
fn forget(mut commands: Commands, shared: Res<Shared>, player: Query<&Transform, With<Player>>, wrecks: Query<(Entity, &Transform), With<Wreck>>) {
    let Ok(p) = player.single() else { return };
    let players = shared.players(Some(p.translation));
    for (e, tf) in &wrecks {
        if players.iter().all(|p| tf.translation.distance(*p) > INCIDENT_FAR) {
            commands.entity(e).despawn();
        }
    }
}

type BeeStuff = Or<(With<Hive>, With<Bee>, With<Wreck>)>;

/// Вышли в меню — ульи, пчёлы и обломки пропадают (в новом мире свои).
fn leave_world(mut commands: Commands, screen: Res<crate::menu::Screen>, q: Query<Entity, BeeStuff>) {
    if matches!(*screen, crate::menu::Screen::Main | crate::menu::Screen::Worlds | crate::menu::Screen::Create) {
        for e in &q {
            commands.entity(e).despawn();
        }
    }
}

/// `/bees` — полянка с роем; `/bees hive` — улей на ближайшее дерево; `/bees drop` — уронить ближайший улей.
#[allow(clippy::too_many_arguments)]
fn command(
    mut commands: Commands,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut chat: ResMut<crate::chat::ChatState>,
    time: Res<Time>,
    assets: Res<BeeAssets>,
    player: Query<&Transform, With<Player>>,
    trees: Query<(Entity, &Solid, &Transform, Option<&PlanIdx>)>,
    hives: Query<(Entity, &Hive, &Transform), Without<HiveFall>>,
    mut forced: MessageWriter<crate::nature::flowers::ForcedPatch>,
) {
    for c in cmds.read() {
        // `/bees [hive|drop]`, `/summon living bee`, `/summon living hive`.
        let sub = match super::summon_living(&c.0) {
            Some(("bee" | "bees", _)) => None,
            Some(("hive", _)) => Some("hive"),
            Some(_) => continue,
            None => {
                let mut w = c.0.split_whitespace();
                if w.next() != Some("bees") {
                    continue;
                }
                w.next()
            }
        };
        let Ok(p) = player.single() else { continue };
        let now = time.elapsed_secs();
        match sub {
            None => {
                let at = p.translation + p.rotation * Vec3::NEG_Z * 4.0;
                forced.write(crate::nature::flowers::ForcedPatch(at.xz()));
                chat.reply("Полянка с пчёлами перед тобой", now);
            }
            Some("hive") => {
                let taken: Vec<Entity> = hives.iter().map(|(_, h, _)| h.tree).collect();
                let best = trees
                    .iter()
                    .filter(|(e, sd, _, _)| sd.kind == TreeKind::Palm && !taken.contains(e))
                    .map(|(e, sd, tf, idx)| (e, sd, tf, idx, tf.translation.distance(p.translation)))
                    .filter(|t| t.4 < 40.0)
                    .min_by(|a, b| a.4.total_cmp(&b.4));
                match best.and_then(|(e, sd, tf, idx, _)| hive_place(tf.translation, &sd.body, idx.map_or(e.to_bits(), |i| i.0)).map(|pl| (e, pl))) {
                    Some((e, (at, out))) => {
                        spawn_hive(&mut commands, &assets, e, at, out);
                        chat.reply(format!("Улей повешен: {:.1} {:.1} {:.1}", at.x, at.y, at.z), now);
                    }
                    None => chat.reply("Рядом нет дерева без улья", now),
                }
            }
            Some("drop") => {
                match hives.iter().min_by(|a, b| a.2.translation.distance(p.translation).total_cmp(&b.2.translation.distance(p.translation))) {
                    Some((e, _, _)) => {
                        commands.entity(e).insert(HiveFall { vel: Vec3::Y * 0.3, spin: Vec3::new(1.2, 0.0, -0.8) });
                        chat.reply("Улей падает", now);
                    }
                    None => chat.reply("Ульев рядом нет", now),
                }
            }
            _ => chat.reply("/bees [hive|drop]", now),
        }
    }
}

pub struct BeesPlugin;

impl Plugin for BeesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Knocked>();
        app.init_resource::<Honey>().add_systems(Startup, setup).add_systems(
            Update,
            (
                hang_hives,
                honey_aim.in_set(crate::drops::Aiming).before(crate::rules::drink),
                honey_take.after(crate::drops::Aiming).run_if(crate::menu::playing),
                knock.before(crate::item_physics::simulate).run_if(crate::menu::in_world),
                command,
                leave_world,
                (swarms, drop_hives, forget).run_if(crate::menu::playing),
                (fall, fly, puppet, net_sting, flap, buzz).chain().run_if(crate::sky::ticking).run_if(crate::menu::playing),
                net_spawn,
                hush.run_if(not(crate::menu::playing)),
            ),
        );
    }
}

/// Модели для просмотра (`model_sheet`).
#[cfg(test)]
pub fn sheet() -> Vec<(String, Geo)> {
    vec![("пчела".into(), bee_geo()), ("крыло".into(), wing_geo()), ("улей".into(), hive_geo())]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hive_refills_after_a_while() {
        let mut h = Honey::default();
        let key = (1, 7);
        assert_eq!(h.left(key, 5.0), 0.0);
        h.taken.insert(key, 100.0);
        assert!(h.left(key, 101.0) > HONEY_SECS - 2.0 && h.left((1, 8), 101.0) == 0.0);
        assert_eq!(h.left(key, 100.0 + HONEY_SECS), 0.0);
    }

    #[test]
    fn models_have_no_nan() {
        for g in [bee_geo(), wing_geo(), hive_geo()] {
            assert!(g.verts() > 20);
            for (tri, _) in g.triangles() {
                assert!(tri.iter().all(|v| v.is_finite()));
            }
        }
    }

    #[test]
    fn hive_roll_is_stable_and_rare() {
        let _lock = terrain::lock_seed(0);
        let palms = (0..10_000u64).filter(|k| hive_roll(*k, false)).count();
        let maples = (0..10_000u64).filter(|k| hive_roll(*k, true)).count();
        assert!((1080..1320).contains(&palms), "пальмы: {palms}");
        assert!((2250..2550).contains(&maples), "клёны: {maples}");
        assert_eq!(hive_roll(42, false), hive_roll(42, false));
    }

    #[test]
    fn hive_hangs_beside_trunk() {
        let body = Body::Trunk { lean: Vec3::new(0.5, 0.0, 0.0), height: 6.0, r0: 0.25, r1: 0.18, rings: 8.0 };
        let base = Vec3::new(10.0, 3.0, -4.0);
        for key in 0..50 {
            let (at, out) = hive_place(base, &body, key).expect("ствол");
            assert!((out.length() - 1.0).abs() < 1e-4 && out.y == 0.0);
            assert!(at.y > base.y + 6.0 * 0.5 && at.y < base.y + 6.0 * 0.7);
            let (c, r) = body.trunk_at(base, at.y - 0.06).expect("на стволе");
            let d = (at - c).with_y(0.0).length();
            assert!(d > r && d < r + 0.3, "от ствола {d}, радиус {r}");
        }
    }

    fn test_bee(mood: Mood) -> Bee {
        Bee { home: Entity::PLACEHOLDER, mood, spots: vec![], target: Vec3::ZERO, vel: Vec3::ZERO, heading: 0.0, speed: 1.0, vy: 0.0, bank: 0.0, timer: 0.0, t: 1.0, seed: 0.0 }
    }

    #[test]
    fn bee_turns_around_smoothly() {
        // Летит в −Z, цель строго сзади: за кадр поворот не больше turn_rate·dt, разворот занимает время.
        let mut b = test_bee(Mood::Calm);
        let dt = 1.0 / 60.0;
        let mut frames = 0;
        while wrap(b.heading - PI).abs() > 0.05 && frames < 600 {
            let before = b.heading;
            steer(&mut b, Vec3::new(0.0, 0.0, 1.0), dt);
            assert!(wrap(b.heading - before).abs() <= turn_rate(Mood::Calm) * dt + 1e-5);
            assert!(b.vel.is_finite());
            frames += 1;
        }
        assert!(frames as f32 * dt > 1.2, "развернулась слишком быстро: {frames} кадров");
        assert!(b.bank.abs() <= 0.55);
    }

    #[test]
    fn angry_bee_heads_to_player_and_spent_flies_away() {
        let mut b = test_bee(Mood::Angry);
        let eyes = Vec3::new(10.0, 1.6, 0.0);
        let v = want_velocity(&b, Vec3::ZERO, Some(eyes));
        assert!(v.x > 3.0, "{v}");
        b.mood = Mood::Spent;
        let v = want_velocity(&b, Vec3::ZERO, Some(eyes));
        assert!(v.x < 0.0 && v.y > 0.0, "{v}");
    }
}
