//! Мирные мобы (Prerelease Part 3, этап 1): общая основа для улиток (`snail`) и хомячков (`hamster`).
//!
//! Устройство:
//! - Мобы — живность вокруг игрока, как рыбы (`fishing::life`): появляются в кольце `SPAWN_MIN..SPAWN_MAX`,
//!   пропадают дальше `DESPAWN` и в сохранение не пишутся (в мире их всё время «столько же»).
//!   Своё появление (биом, редкость, группы) решает модуль вида; здесь — `spawn_spot`, `can_stand`, счёт `count`.
//! - Ходьба: `Walker` + `walk` — шаг по рельефу (`camp::mine::ground`), без воды, крутых склонов и шахты,
//!   обход стволов и камней (`nature::Obstacles`), наклон по склону. Модуль вида задаёт скорость и паузы.
//! - Прицел: `CritterAim` — ближайший моб под прицелом в пределах удара (набор `drops::Aiming`).
//! - Удар: `building::breaking::Blow`, пока моб под прицелом, → `CritterHit` (улитку пустой рукой не убить).
//!   Сильный бросок предмета в улитку (`thrown`) — тоже удар. Друг в друга не входят (`separate`).
//!   Что дальше (панцирь, смерть игрока) — в модуле вида.
//! - Пчёлы (`bees`) летают и с этой основой не связаны: свои рои у цветов и ульев, по ним не бьют.
//! - `/critter <snail|hamster> [n]` → `CritterSummon` рядом с игроком (обрабатывает модуль вида).
//! - Мультиплеер (`net::sync_critters`, docs/WORLD_SYNC.md этап D): животных ведёт хост — появление вокруг
//!   всех игроков (`Shared::players`), пропадание дальше `DESPAWN` от всех. У гостя свои не появляются и не
//!   думают (`simulate`), животные хоста приходят `NetSpawn` и помечены `NetCritter`; их положение пишет сеть,
//!   а модуль вида досчитывает только анимацию (`NetAnim`). Внешность для гостей — `Look`.

pub mod bees;
pub mod hamster;
pub mod snail;

pub use bees::BeeHome;

use crate::drops::{Aiming, ray_hit};
use crate::nature::Obstacles;
use crate::nature::models::Rng;
use crate::player::{Player, PlayerCamera};
use crate::water::WATER_Y;
use bevy::prelude::*;

/// Где появляются (от игрока) и где пропадают, метры.
pub const SPAWN_MIN: f32 = 9.0;
pub const SPAWN_MAX: f32 = 34.0;
pub const DESPAWN: f32 = 65.0;
/// Круче этого (высота на метр) не ходят.
const MAX_SLOPE: f32 = 0.9;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    Snail,
    Hamster,
}

impl Kind {
    pub const ALL: [Kind; 2] = [Kind::Snail, Kind::Hamster];

    pub fn id(self) -> &'static str {
        match self {
            Kind::Snail => "snail",
            Kind::Hamster => "hamster",
        }
    }

    pub fn from_id(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == s)
    }
}

/// Любой мирный моб. `radius` — для прицела и обхода препятствий.
#[derive(Component, Clone, Copy, Debug)]
pub struct Critter {
    pub kind: Kind,
    pub radius: f32,
}

/// Ходьба по рельефу. `speed` м/с задаёт модуль вида; `turn` — желаемый поворот, рад/с.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Walker {
    pub heading: f32,
    pub speed: f32,
    pub turn: f32,
    /// Последний шаг упёрся (вода, склон, край) — модулю вида стоит развернуться.
    pub blocked: bool,
}

impl Walker {
    pub fn new(heading: f32) -> Self {
        Self { heading, ..default() }
    }

    /// Направление взгляда по земле (heading 0 смотрит в −Z, как yaw игрока).
    pub fn forward(&self) -> Vec2 {
        Vec2::new(-self.heading.sin(), -self.heading.cos())
    }
}

/// Моб под прицелом (ближайший) и расстояние до него.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct CritterAim(pub Option<(Entity, f32)>);

/// По мобу ударили (инструментом или рукой).
#[derive(Message, Clone, Copy, Debug)]
pub struct CritterHit {
    pub entity: Entity,
    pub kind: Kind,
}

/// `/critter <kind> [n]`: появиться рядом с игроком.
#[derive(Message, Clone, Copy, Debug)]
pub struct CritterSummon {
    pub kind: Kind,
    pub count: usize,
    pub at: Vec3,
}

/// Высота земли, где моб может стоять: не вода, не шахта, не под навесом.
pub fn ground(p: Vec2) -> Option<f32> {
    if crate::camp::mine::inside(Vec3::new(p.x, crate::world::terrain::surface_y(p.x, p.y) - 0.5, p.y))
        && crate::camp::layout::in_shaft(p.x, p.y)
    {
        return None;
    }
    let y = crate::world::terrain::surface_y(p.x, p.y);
    let g = crate::camp::mine::ground(Vec3::new(p.x, y + 0.5, p.y));
    (g > WATER_Y + 0.05 && !crate::world::brooks::wet(p.x, p.y, g)).then_some(g)
}

/// Наклон земли (рост высоты на метр) в точке.
pub fn slope(p: Vec2) -> f32 {
    let h = |x: f32, z: f32| crate::world::terrain::surface_y(x, z);
    let dx = h(p.x + 0.3, p.y) - h(p.x - 0.3, p.y);
    let dz = h(p.x, p.y + 0.3) - h(p.x, p.y - 0.3);
    Vec2::new(dx, dz).length() / 0.6
}

/// Можно ли здесь стоять: земля есть, не круто, не в стволе или камне.
pub fn can_stand(p: Vec2, r: f32, obstacles: &Obstacles) -> bool {
    ground(p).is_some() && slope(p) < MAX_SLOPE && obstacles.push_out(p, r).distance_squared(p) < 1e-4
}

/// Случайная точка в кольце вокруг игрока, где можно стоять (до `tries` попыток).
pub fn spawn_spot(rng: &mut Rng, player: Vec3, r: f32, obstacles: &Obstacles, tries: usize) -> Option<Vec3> {
    (0..tries).find_map(|_| {
        let a = rng.range(0.0, std::f32::consts::TAU);
        let d = rng.range(SPAWN_MIN, SPAWN_MAX);
        let p = player.xz() + Vec2::from_angle(a) * d;
        if !can_stand(p, r, obstacles) {
            return None;
        }
        ground(p).map(|y| Vec3::new(p.x, y, p.y))
    })
}

/// Точка рядом с `at` (для групп и `/critter`), где можно стоять.
pub fn near_spot(rng: &mut Rng, at: Vec2, spread: f32, r: f32, obstacles: &Obstacles) -> Option<Vec3> {
    (0..8).find_map(|_| {
        let p = at + Vec2::new(rng.range(-spread, spread), rng.range(-spread, spread));
        if !can_stand(p, r, obstacles) {
            return None;
        }
        ground(p).map(|y| Vec3::new(p.x, y, p.y))
    })
}

/// Поворот модели: вперёд по `heading`, «вверх» — по нормали склона (наполовину, чтобы не ложились набок).
pub fn ground_rotation(p: Vec2, heading: f32) -> Quat {
    let h = |x: f32, z: f32| crate::world::terrain::surface_y(x, z);
    let n = Vec3::new(h(p.x - 0.3, p.y) - h(p.x + 0.3, p.y), 0.6, h(p.x, p.y - 0.3) - h(p.x, p.y + 0.3)).normalize_or(Vec3::Y);
    let up = (Vec3::Y + n).normalize_or(Vec3::Y);
    let yaw = Quat::from_rotation_y(heading);
    Quat::from_rotation_arc(Vec3::Y, up) * yaw
}

/// Шаг ходьбы: поворот, движение по земле, обход препятствий. Упёрся — стоит, `blocked = true`.
pub fn walk(tf: &mut Transform, w: &mut Walker, r: f32, dt: f32, obstacles: &Obstacles) {
    w.heading += w.turn * dt;
    let from = tf.translation.xz();
    let mut to = from + w.forward() * w.speed * dt;
    to = obstacles.push_out(to, r);
    w.blocked = false;
    if w.speed > 0.0 && (ground(to).is_none() || slope(to) >= MAX_SLOPE) {
        to = from;
        w.blocked = true;
    }
    if let Some(y) = ground(to) {
        tf.translation = Vec3::new(to.x, y, to.y);
    }
    tf.rotation = ground_rotation(to, w.heading);
}

/// Существа, которых `/summon living` вызывает не рыбалка (`fishing::life`), а другие модули.
pub const SUMMON_NAMES: [&str; 6] = ["snail", "hamster", "bee", "hive", "birds", "kevin"];

/// `/summon living <имя> [аргумент]` → (имя, аргумент).
pub fn summon_living(cmd: &str) -> Option<(&str, Option<&str>)> {
    let mut w = cmd.split_whitespace();
    (w.next() == Some("summon") && w.next() == Some("living")).then_some(())?;
    let name = w.next()?;
    Some((name, w.next()))
}

/// Сколько мобов вида рядом с точкой (ближе `DESPAWN`): лимиты считаются у каждого игрока свои.
pub fn count_near(q: &Query<(&Critter, &Transform)>, kind: Kind, at: Vec3) -> usize {
    q.iter().filter(|(c, tf)| c.kind == kind && tf.translation.xz().distance(at.xz()) <= DESPAWN).count()
}

// ---------- Мультиплеер ----------

/// Кто ведёт животных. Пишет `net::sync_critters` каждый кадр; без сети — по умолчанию (всё своё).
#[derive(Resource, Default, Clone, Debug)]
pub struct Shared {
    /// Гость: животных ведёт хост, здесь только показ.
    pub guest: bool,
    /// Положения других игроков (у хоста — гостей).
    pub others: Vec<Vec3>,
    /// У хоста: вибрация шагов каждого из `others` (для Кевина).
    pub others_vib: Vec<f32>,
    /// У гостя: где хост.
    pub host: Option<Vec3>,
    /// У гостя: Кевина сейчас ведёт хост.
    pub kevin_remote: bool,
}

impl Shared {
    /// Все игроки: свой (если есть) и остальные.
    pub fn players(&self, me: Option<Vec3>) -> Vec<Vec3> {
        me.into_iter().chain(self.others.iter().copied()).collect()
    }

    /// Гость, а хост ближе `r` к точке: здесь всё ведёт хост.
    pub fn host_near(&self, p: Vec3, r: f32) -> bool {
        self.guest && self.host.is_some_and(|h| h.distance(p) < r)
    }
}

/// Кевина думает этот игрок (у гостя — пока хост не прислал своего).
pub fn kevin_local(s: Res<Shared>) -> bool {
    !s.kevin_remote
}

/// Животных ведёт этот игрок (без сети или хост).
pub fn simulate(s: Res<Shared>) -> bool {
    !s.guest
}

/// Ближайший к точке игрок.
pub fn nearest(players: &[Vec3], p: Vec3) -> Option<Vec3> {
    players.iter().copied().min_by(|a, b| a.distance_squared(p).total_cmp(&b.distance_squared(p)))
}

/// Вокруг кого бросать появление: случайный игрок.
pub fn spawn_center(rng: &mut Rng, players: &[Vec3]) -> Option<Vec3> {
    (!players.is_empty()).then(|| players[((rng.next() * players.len() as f32) as usize).min(players.len() - 1)])
}

/// Животное хоста у гостя: номер у хоста. Не думает, положение пишет `net::sync_critters`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetCritter(pub u32);

/// Состояние для анимации из сети (хомячок — номер `State`, пчела — `Mood`).
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct NetAnim(pub u8);

/// Внешность для гостей: из этого модуль вида собирает такую же модель.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look(pub u32);

/// Вид животного в сети.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NetKind {
    Snail,
    Hamster,
    Bee,
}

/// Гостю: собрать животное хоста (обрабатывает модуль вида и ставит `NetCritter`).
#[derive(Message, Clone, Copy, Debug)]
pub struct NetSpawn {
    pub id: u32,
    pub kind: NetKind,
    pub look: u32,
    pub scale: f32,
    pub at: Vec3,
    pub rot: Quat,
}

pub struct CrittersPlugin;

impl Plugin for CrittersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CritterAim>()
            .init_resource::<Shared>()
            .add_message::<NetSpawn>()
            .add_message::<CritterHit>()
            .add_message::<CritterSummon>()
            .add_systems(
                Update,
                (
                    despawn_far.run_if(simulate),
                    separate.run_if(simulate).run_if(crate::sky::ticking),
                    thrown.before(crate::item_physics::simulate).run_if(crate::menu::in_world),
                    aim.in_set(Aiming),
                    hits.after(Aiming).run_if(crate::menu::playing),
                    command,
                    leave_world,
                ),
            )
            .add_plugins((snail::SnailPlugin, hamster::HamsterPlugin, bees::BeesPlugin));
    }
}

fn despawn_far(mut commands: Commands, shared: Res<Shared>, player: Query<&Transform, With<Player>>, q: Query<(Entity, &Transform), With<Critter>>) {
    let Ok(p) = player.single() else { return };
    let all = shared.players(Some(p.translation));
    for (e, tf) in &q {
        if all.iter().all(|p| tf.translation.xz().distance(p.xz()) > DESPAWN) {
            commands.entity(e).despawn();
        }
    }
}

/// Вышли в меню — мобы пропадают (новый мир начнётся без чужих).
fn leave_world(mut commands: Commands, screen: Res<crate::menu::Screen>, q: Query<Entity, With<Critter>>) {
    if matches!(*screen, crate::menu::Screen::Main | crate::menu::Screen::Worlds | crate::menu::Screen::Create) {
        for e in &q {
            commands.entity(e).despawn();
        }
    }
}

fn aim(camera: Query<&GlobalTransform, With<PlayerCamera>>, q: Query<(Entity, &Critter, &Transform)>, mut out: ResMut<CritterAim>) {
    out.0 = None;
    let Ok(cam) = camera.single() else { return };
    for (e, c, tf) in &q {
        let centre = tf.translation + tf.rotation * Vec3::Y * c.radius * 0.6;
        if let Some(d) = ray_hit(cam, centre, c.radius.max(0.12))
            && out.0.is_none_or(|(_, best)| d < best)
        {
            out.0 = Some((e, d));
        }
    }
}

fn hits(
    mut blows: MessageReader<crate::building::breaking::Blow>,
    aim: Res<CritterAim>,
    q: Query<&Critter>,
    mut out: MessageWriter<CritterHit>,
) {
    for b in blows.read() {
        if let Some((e, _)) = aim.0
            && let Ok(c) = q.get(e)
            // Пустой рукой улитку не убить: нужен инструмент или сильный бросок (правка 2026-12-16).
            && (b.tool.is_some() || c.kind != Kind::Snail)
        {
            out.write(CritterHit { entity: e, kind: c.kind });
        }
    }
}

/// Бросок быстрее этого, м/с, — сильный (полный заряд Q — 26, слабый — 7).
pub const HARD_THROW: f32 = 16.0;

/// Ближе всего точка `c` к отрезку полёта из `a` за шаг `step`.
pub fn pass_distance(a: Vec3, step: Vec3, c: Vec3) -> f32 {
    let t = ((c - a).dot(step) / step.length_squared().max(1e-8)).clamp(0.0, 1.0);
    (a + step * t).distance(c)
}

/// Сильно брошенный предмет попал в улитку — это удар. Предмет дальше летит вяло.
fn thrown(
    time: Res<Time>,
    mut items: Query<(&mut crate::item_physics::ItemBody, &Transform), With<crate::drops::Dropped>>,
    snails: Query<(Entity, &Critter, &Transform), Without<crate::drops::Dropped>>,
    mut out: MessageWriter<CritterHit>,
) {
    let dt = time.delta_secs().min(1.0 / 30.0);
    for (mut b, tf) in &mut items {
        if b.held || b.resting || b.vel.length_squared() < HARD_THROW * HARD_THROW {
            continue;
        }
        let step = b.vel * dt;
        let hit = snails.iter().find(|(_, c, s)| c.kind == Kind::Snail && pass_distance(tf.translation, step, s.translation + s.rotation * Vec3::Y * c.radius * 0.6) < c.radius + b.radius * 0.8);
        if let Some((entity, c, _)) = hit {
            out.write(CritterHit { entity, kind: c.kind });
            b.vel *= 0.35;
        }
    }
}

/// Сколько места занимает животное, м.
fn room(c: &Critter, scale: f32) -> f32 {
    match c.kind {
        Kind::Snail => 0.11 * scale,
        Kind::Hamster => 0.048 * scale,
    }
}

/// Быстрее этого животные не раздвигаются, м/с: расходятся плавно, а не прыжком.
const PART_SPEED: f32 = 0.9;

/// Животные не стоят друг в друге: пересеклись — расходятся, но не в воду и не в стену.
fn separate(time: Res<Time>, obstacles: Res<Obstacles>, mut q: Query<(&Critter, &mut Transform)>) {
    let most = PART_SPEED * time.delta_secs().min(0.1);
    let mut pairs = q.iter_combinations_mut();
    while let Some([(ca, mut a), (cb, mut b)]) = pairs.fetch_next() {
        let (pa, pb) = (a.translation.xz(), b.translation.xz());
        let min = room(ca, a.scale.x) + room(cb, b.scale.x);
        let d = pb - pa;
        if d.length_squared() >= min * min || (a.translation.y - b.translation.y).abs() > min {
            continue;
        }
        let n = d.try_normalize().unwrap_or(Vec2::X);
        let by = ((min - d.length()) * 0.5).min(most);
        for (tf, to, r) in [(&mut a, pa - n * by, ca.radius), (&mut b, pb + n * by, cb.radius)] {
            if can_stand(to, r, &obstacles)
                && let Some(y) = ground(to)
            {
                tf.translation = Vec3::new(to.x, y, to.y);
            }
        }
    }
}

fn command(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut chat: ResMut<crate::chat::ChatState>,
    time: Res<Time>,
    shared: Res<Shared>,
    player: Query<&Transform, With<Player>>,
    mut out: MessageWriter<CritterSummon>,
    (near, mut hit): (Query<(Entity, &Critter, &Transform)>, MessageWriter<CritterHit>),
) {
    for c in cmds.read() {
        // Отладка: `/critter hit` — ударить всех мобов ближе 8 м.
        if c.0.trim() == "critter hit" {
            let Ok(p) = player.single() else { continue };
            for (entity, c, tf) in &near {
                if tf.translation.distance(p.translation) < 8.0 {
                    hit.write(CritterHit { entity, kind: c.kind });
                }
            }
            continue;
        }
        // Отладка поз: `/critter pose sit|ball|flat` (`hamster::pose_command`).
        if c.0.trim().starts_with("critter pose") {
            continue;
        }
        // `/critter snail 3` и `/summon living snail 3` — одно и то же.
        let (kind, n) = if let Some((name, n)) = summon_living(&c.0) {
            match Kind::from_id(name) {
                Some(k) => (Some(k), n),
                None => continue,
            }
        } else {
            let mut w = c.0.split_whitespace();
            if w.next() != Some("critter") {
                continue;
            }
            (w.next().and_then(Kind::from_id), w.next())
        };
        let count = n.and_then(|n| n.parse().ok()).unwrap_or(1usize).clamp(1, 20);
        if shared.guest {
            chat.reply("В сети животных ведёт хост: вызвать может только он".to_string(), time.elapsed_secs());
            continue;
        }
        match (kind, player.single()) {
            (Some(kind), Ok(p)) => {
                let at = p.translation + p.rotation * Vec3::NEG_Z * 3.0;
                out.write(CritterSummon { kind, count, at });
            }
            _ => chat.reply("/critter snail|hamster [сколько]".to_string(), time.elapsed_secs()),
        }
    }
}

/// Модели для просмотра (`model_sheet`).
#[cfg(test)]
pub fn sheet() -> Vec<(String, crate::structures::geo::Geo)> {
    let (a, b, c) = snail::SHELL_COLORS[0];
    let mut v = bees::sheet();
    v.extend(hamster::sheet());
    v.push(("улитка тело".into(), snail::body_geo([0.52, 0.47, 0.40], [0.70, 0.65, 0.56])));
    v.push(("улитка раковина".into(), snail::shell_geo(a, b, c)));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_throw_does_not_skip_a_snail() {
        // За кадр предмет пролетает 0,8 м: улитка посередине пути задета, в стороне — нет.
        let step = Vec3::X * 0.8;
        assert!(pass_distance(Vec3::ZERO, step, Vec3::new(0.4, 0.1, 0.0)) < 0.11);
        assert!(pass_distance(Vec3::ZERO, step, Vec3::new(0.4, 0.0, 0.9)) > 0.8);
        assert!(pass_distance(Vec3::ZERO, step, Vec3::new(2.0, 0.0, 0.0)) > 1.1);
    }

    #[test]
    fn critters_part_until_they_do_not_touch() {
        let _seed = crate::world::terrain::lock_seed(0);
        let mut app = App::new();
        app.init_resource::<Obstacles>().insert_resource(Time::<()>::default()).add_systems(Update, separate);
        // Ровная суша у лагеря.
        let at = (0..400).map(|k| Vec2::new(8.0 + (k % 20) as f32, 4.0 + (k / 20) as f32)).find(|p| can_stand(*p, 0.3, &Obstacles::default()) && can_stand(*p + Vec2::X, 0.3, &Obstacles::default())).expect("суша");
        let put = |x: f32| Transform::from_translation((at + Vec2::X * x).extend(0.0).xzy().with_y(ground(at).unwrap())).with_scale(Vec3::splat(4.5));
        let a = app.world_mut().spawn((Critter { kind: Kind::Hamster, radius: 0.26 }, put(0.0))).id();
        let b = app.world_mut().spawn((Critter { kind: Kind::Hamster, radius: 0.26 }, put(0.02))).id();
        for _ in 0..120 {
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_millis(16));
            app.update();
        }
        let p = |e| app.world().get::<Transform>(e).unwrap().translation.xz();
        assert!(p(a).distance(p(b)) > 0.4, "{}", p(a).distance(p(b)));
    }
}
