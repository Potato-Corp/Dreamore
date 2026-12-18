//! Рыбалка (FishingPlugin). Зажми ЛКМ с удочкой — заряд (удилище уходит за плечо, у прицела
//! шкала), отпусти — заброс: поплавок летит по взгляду, дальность от заряда. Упал на землю —
//! леска сама сматывается. В воде ждёт поклёвки; клюнуло («!») — ЛКМ за ~1 с, иначе рыба уходит.
//! Подсёк — мини-игра: стрелка ездит по планке, ЛКМ — остановить. Красная — рыба ушла, жёлтая —
//! ещё попытка, зелёная — катушка на удочке сама крутится и подтягивает рыбу, потом рыба вылетает
//! из воды к игроку и идёт в инвентарь (или в корзину рядом).
//! Все числа — `assets/config/fishing.ron`.

pub mod config;
pub mod finds;
mod life;
mod remote;
pub mod species;
mod ui;

use crate::chat::{ChatCommand, ChatState};
use crate::drops::{Aiming, Interact, ray_hit};
use crate::hands::{HandLock, RodTip};
use crate::net::sync_drops::{NetBasket, NetSpawnBasket};
use crate::inventory::{Gain, Inventory, InventoryUi, Item, Notice, Tool};
use crate::nature::models::Rng;
use crate::player::{Player, PlayerCamera};
use crate::splash::SplashRequests;
use crate::water::{WATER_Y, WaterRipples};
use crate::world::terrain;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};
pub use config::FishingConfig;
pub use life::LiveFish;
use bevy::platform::collections::HashMap;
use species::{Challenge, Species, challenge, pick, pick_lucky, zone};

/// Сегментов лески.
const LINE_SEGS: usize = 16;
/// Корзина ближе этого собирает улов.
const BASKET_RANGE: f32 = 16.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Phase {
    #[default]
    Idle,
    /// ЛКМ зажата: копится заряд заброса.
    Charging,
    Flying,
    Waiting,
    Bite,
    /// Подсекли: стрелка ездит по планке, ЛКМ — остановить.
    Game,
    /// Попал в зелёную: катушка сама крутится, рыба подтягивается.
    Reeling,
    /// Вытащили: рыба летит к игроку.
    Caught,
    /// Сорвалась: короткий показ итога, потом сматывается.
    Result,
}

/// Мини-игра: где стрелка (0 — низ планки, 1 — верх), где зелёная зона, сколько попыток было;
/// потом подмотка (прогресс 0..1), натяжение и рывки — только для вида удилища и поплавка.
#[derive(Clone, Copy, Debug, Default)]
pub struct Game {
    pub pos: f32,
    dir: f32,
    pub center: f32,
    pub ch: Option<Challenge>,
    pub tries: u8,
    /// Итог: 0 красная (ушла), 1 жёлтая, 2 зелёная; сколько секунд он показан.
    pub result: Option<u8>,
    pub flash: f32,
    /// Куда ползёт зона у редких рыб.
    zone_dir: f32,
    /// Остановил в самой середине зелёной.
    pub perfect: bool,
    /// Подмотка после зелёной: 0..1.
    pub progress: f32,
    pub tension: f32,
    /// Сила текущего рывка 0..1 и его сторона (−1 влево, 1 вправо).
    pub pull: f32,
    pub pull_dir: f32,
    next_pull: f32,
    /// Угол ручки катушки, рад.
    pub spin: f32,
}

/// Карточка улова сверху экрана.
#[derive(Clone, Copy, Debug)]
pub struct Card {
    pub species: Species,
    pub mass: f32,
    pub new: bool,
    pub record: bool,
    pub perfect: bool,
    pub streak: u32,
    pub age: f32,
}

#[derive(Resource, Default)]
pub struct Fishing {
    pub phase: Phase,
    timer: f32,
    /// Заряд заброса 0..1.
    pub charge: f32,
    bobber: Vec3,
    /// Куда упал поплавок (вываживание тянет его отсюда к игроку).
    hook_at: Vec3,
    vel: Vec3,
    depth: f32,
    /// Уровень воды заброса: море (`WATER_Y`) или пруд и речка Янтарного Леса.
    level: f32,
    /// Заброс в пруд Янтарного Леса: клюют рыбы леса (`species::Home::Amber`).
    amber: bool,
    catch: Option<(Species, f32)>,
    /// Вместо рыбы на крючке находка: предмет и сколько (`finds`).
    find: Option<(Item, u32)>,
    pub game: Game,
    /// Следующая поклёвка — эта рыба (команда /fish).
    forced: Option<Species>,
    /// После сматывания ЛКМ ещё зажата: не забрасывать снова, пока не отпустят.
    hold: bool,
    rng: Option<Rng>,
    /// Пробная поклёвка: сколько секунд назад поплавок дёрнулся и когда следующая.
    nibble: f32,
    next_nibble: f32,
    /// Уловы подряд без срыва: чем больше, тем чаще редкие.
    pub streak: u32,
    pub card: Option<Card>,
    /// Коллекция: лучший вес каждого пойманного вида.
    pub log: HashMap<Species, f32>,
    /// Выданные награды бестиария рыб, биты по `finds::MILESTONES` (строка сохранения `fishreward`).
    pub rewards: u8,
    /// Через столько секунд проверить награды бестиария (после улова, когда бестиарий уже обновился).
    recheck: Option<f32>,
    /// Счётчики для рук: сколько было забросов и рывков удилища назад (обрыв, сход).
    pub casts: u32,
    pub snaps: u32,
    /// Летящая к игроку рыба: откуда, куда.
    fly: Option<(Vec3, Vec3)>,
    /// Заморозка для снимков (/rod, /fish … reel): ввод и время не меняют состояние.
    freeze: bool,
}

impl Fishing {
    /// Уровень воды под поплавком.
    fn water(&self) -> f32 {
        if self.level > 0.0 { self.level } else { WATER_Y }
    }

    /// Насколько вода пруда сейчас выше спокойного уровня (накат); у моря поплавок качается сам.
    fn lift(&self, s: &crate::water::WaterSettings, time: &Time) -> f32 {
        if (self.water() - WATER_Y).abs() < 0.01 || matches!(self.phase, Phase::Flying | Phase::Caught) {
            return 0.0;
        }
        crate::water::pond_lift(s, self.bobber.xz(), time.elapsed_secs_wrapped())
    }
}

/// Пробная поклёвка ещё видна (поплавок дёргается).
const NIBBLE_SECS: f32 = 0.35;

impl Fishing {
    fn rng(&mut self) -> &mut Rng {
        self.rng.get_or_insert_with(|| Rng::new(0xF15B))
    }

    /// Бросить рыбалку целиком (смерть): поплавок убран, ЛКМ надо отпустить перед новым забросом.
    pub fn cancel(&mut self) {
        self.reel();
    }

    fn reel(&mut self) {
        self.phase = Phase::Idle;
        self.game = Game::default();
        self.catch = None;
        self.find = None;
        self.charge = 0.0;
        self.fly = None;
        self.hold = true;
        self.freeze = false;
    }

    /// Что на крючке после подсечки: рыба с весом или находка.
    pub fn hooked(&self) -> Option<Hooked> {
        self.catch.map(|(s, m)| Hooked::Fish(s, m)).or(self.find.map(|(i, n)| Hooked::Find(i, n)))
    }

    /// Поймано новое: через полсекунды проверить награды бестиария (`bestiary_rewards`).
    pub fn recheck(&mut self) {
        self.recheck = Some(0.5);
    }

    /// Удача с учётом «Мастера-рыболова».
    fn luck(&self, mods: crate::inventory::Mods) -> f32 {
        mods.rod_luck() * if finds::master(self.rewards) { finds::MASTER_LUCK } else { 1.0 }
    }

    /// Поплавок над водой или в ней: виден другим игрокам (`net::visible::fill`).
    pub fn bobber_out(&self) -> bool {
        matches!(self.phase, Phase::Flying | Phase::Waiting | Phase::Bite | Phase::Game | Phase::Reeling | Phase::Result)
    }

    /// Где поплавок (для изгиба удилища).
    pub fn bobber(&self) -> Vec3 {
        self.bobber
    }

    /// Доля вываживания 0..1 для удилища (изгиб) и лески (цвет).
    pub fn tension(&self) -> f32 {
        match self.phase {
            Phase::Game | Phase::Reeling => self.game.tension,
            Phase::Bite => 0.25,
            Phase::Caught => 0.15,
            _ => 0.0,
        }
    }
}

/// Что вытаскиваем.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hooked {
    Fish(Species, f32),
    Find(Item, u32),
}

#[derive(Component)]
struct Bobber;

#[derive(Component)]
struct LineSeg(usize);

/// Светящееся кольцо на воде вокруг поплавка.
#[derive(Component)]
struct BobberRing;

/// Пойманная рыба в полёте к игроку.
#[derive(Component)]
struct FlyingFish;

#[derive(Resource)]
struct RingMats {
    calm: Handle<StandardMaterial>,
    bite: Handle<StandardMaterial>,
}

#[derive(Resource)]
struct LineMat(Handle<StandardMaterial>);

/// Поставить корзину с уловом (загрузка сохранения).
#[derive(Message, Clone, Debug)]
pub struct SpawnBasket {
    pub at: Vec3,
    pub yaw: f32,
    pub fish: Vec<(Species, u32)>,
}

/// Поставленная корзина с уловом.
#[derive(Component, Default)]
pub struct Basket {
    pub fish: Vec<(Species, u32)>,
}

impl Basket {
    pub fn count(&self) -> u32 {
        self.fish.iter().map(|f| f.1).sum()
    }

    fn put(&mut self, s: Species) {
        match self.fish.iter_mut().find(|f| f.0 == s) {
            Some(f) => f.1 += 1,
            None => self.fish.push((s, 1)),
        }
    }
}

#[derive(Resource)]
struct BasketAssets {
    mesh: Handle<Mesh>,
    mat: Handle<StandardMaterial>,
    /// Низ модели относительно её начала (чтобы ставить на землю).
    bottom: f32,
}

const BASKET_SCALE: f32 = 1.5;

pub struct FishingPlugin;

impl Plugin for FishingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Fishing>()
            .insert_resource(FishingConfig::load())
            .add_message::<SpawnBasket>()
            .add_systems(Update, (restore_baskets, config::reload))
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (
                    commands_in,
                    input,
                    simulate,
                    fly_catch,
                    bestiary_rewards.run_if(crate::menu::playing),
                    place_basket,
                    use_basket.run_if(crate::menu::playing).after(Aiming),
                    lock,
                )
                    .chain(),
            )
            .add_systems(Update, aim_basket.in_set(Aiming))
            .add_systems(PostUpdate, (draw_line, draw_ring).after(TransformSystems::Propagate))
            .add_plugins((life::LifePlugin, ui::FishingUiPlugin, remote::RemotePlugin));
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Яркий поплавок: красная шапка, белый пояс, жёлтая светящаяся антенна.
    let glow = |m: &mut Assets<StandardMaterial>, c: [f32; 3], e: f32| {
        m.add(StandardMaterial {
            base_color: Color::srgb(c[0], c[1], c[2]),
            emissive: LinearRgba::rgb(c[0] * e, c[1] * e, c[2] * e),
            perceptual_roughness: 0.35,
            ..default()
        })
    };
    let red = glow(&mut materials, [1.0, 0.16, 0.22], 0.35);
    let white = glow(&mut materials, [1.0, 1.0, 1.0], 0.25);
    let yellow = glow(&mut materials, [1.0, 0.86, 0.15], 2.5);
    // Поплавок из гладких цилиндров (этап B правок 2026-12-10).
    let cube = |m: &mut Assets<Mesh>, x: f32, y: f32| m.add(Cylinder::new(x * 0.5, y).mesh().resolution(14));
    let parts = vec![
        (cube(&mut meshes, 0.16, 0.08), red.clone(), 0.05),
        (cube(&mut meshes, 0.17, 0.035), white.clone(), 0.0),
        (cube(&mut meshes, 0.12, 0.07), red, -0.05),
        (cube(&mut meshes, 0.03, 0.12), white, 0.14),
        (cube(&mut meshes, 0.05, 0.05), yellow, 0.22),
    ];
    commands
        .spawn((Bobber, Transform::default(), Visibility::Hidden))
        .with_children(|c| {
            for (mesh, mat, y) in parts.iter().cloned() {
                c.spawn((Mesh3d(mesh), MeshMaterial3d(mat), Transform::from_xyz(0.0, y, 0.0), NotShadowCaster));
            }
        });
    // Кольцо на воде: бирюзовое в ожидании, оранжевое на поклёвке.
    let ring_mat = |m: &mut Assets<StandardMaterial>, c: [f32; 3]| {
        m.add(StandardMaterial {
            base_color: Color::srgba(c[0], c[1], c[2], 0.55),
            emissive: LinearRgba::rgb(c[0], c[1], c[2]),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        })
    };
    let rings = RingMats {
        calm: ring_mat(&mut materials, [0.35, 1.0, 0.95]),
        bite: ring_mat(&mut materials, [1.0, 0.55, 0.1]),
    };
    commands.spawn((
        BobberRing,
        Mesh3d(meshes.add(Annulus::new(0.85, 1.0))),
        MeshMaterial3d(rings.calm.clone()),
        Transform::default(),
        Visibility::Hidden,
        NotShadowCaster,
    ));
    commands.insert_resource(rings);
    // Леска светлая; цвет меняется с натяжением (draw_line).
    let line = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.96, 0.82),
        unlit: true,
        ..default()
    });
    let seg = meshes.add(Cylinder::new(0.5, 1.0).mesh().resolution(8).build().rotated_by(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)));
    for i in 0..LINE_SEGS {
        commands.spawn((
            LineSeg(i),
            Mesh3d(seg.clone()),
            MeshMaterial3d(line.clone()),
            Transform::default(),
            Visibility::Hidden,
            NotShadowCaster,
        ));
    }
    commands.insert_resource(LineMat(line));
    // Поплавки и лески других игроков (`remote`): те же части, леска своего цвета, не меняется.
    let other_line = materials.add(StandardMaterial { base_color: Color::srgb(1.0, 0.96, 0.82), unlit: true, ..default() });
    commands.insert_resource(remote::Parts { bobber: parts, seg: seg.clone(), line: other_line });
    let basket = crate::hands::models::item(Item::FishBasket);
    let bottom = match basket.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(bevy::mesh::VertexAttributeValues::Float32x3(v)) => {
            v.iter().map(|p| p[1]).fold(f32::MAX, f32::min)
        }
        _ => 0.0,
    };
    commands.insert_resource(BasketAssets {
        mesh: meshes.add(basket),
        mat: materials.add(StandardMaterial {
            perceptual_roughness: 0.85,
            reflectance: 0.1,
            ..default()
        }),
        bottom,
    });
}

/// Мышь у игры (не в окне инвентаря и не в чате).
fn playing(cursor: &Query<&CursorOptions, With<PrimaryWindow>>, ui: &InventoryUi, chat: &ChatState) -> bool {
    cursor
        .single()
        .is_ok_and(|c| c.grab_mode != CursorGrabMode::None)
        && !ui.open
        && !chat.open
}

/// Конец лески у удочки: кончик удилища или точка справа перед глазами.
fn tip(rod: &RodTip, cam: &GlobalTransform) -> Vec3 {
    rod.0.unwrap_or_else(|| {
        cam.translation() + cam.forward().as_vec3() * 0.8 + cam.right().as_vec3() * 0.35
            + Vec3::Y * 0.25
    })
}

/// Сложность рыбы для катушки (1 — обычная, больше — сильнее тянет).
fn difficulty(ch: &Challenge) -> f32 {
    (ch.speed / 0.9).clamp(0.6, 3.0)
}

/// Глубже этого по ступням — игрок «в воде», м.
const WET: f32 = 0.15;

/// ЛКМ: заряд и заброс, сматывание, подсечка, остановка стрелки.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn input(
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    (cursor, ui, chat, inv): (Query<&CursorOptions, With<PrimaryWindow>>, Res<InventoryUi>, Res<ChatState>, Res<Inventory>),
    (sky, cfg, rod): (Res<crate::sky::SkyState>, Res<FishingConfig>, Res<RodTip>),
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    fish: Query<(&LiveFish, &Transform)>,
    mut f: ResMut<Fishing>,
    mut notice: ResMut<Notice>,
    mut used: MessageWriter<crate::inventory::ToolUsed>,
    dead: Res<crate::death_system::DeathState>,
    feet: Query<&Transform, With<Player>>,
) {
    let dt = time.delta_secs().min(0.05);
    if f.freeze {
        return;
    }
    // Стоя в воде не рыбачат: ни забросить, ни вести рыбу.
    // Речки и пруды Янтарного Леса мелкие: там нельзя, если зашёл глубже колена.
    let wet = feet.single().is_ok_and(|tf| {
        let p = tf.translation;
        crate::water::depth_at(p) > WET || crate::world::brooks::level_at(p.x, p.z).is_some_and(|l| l - p.y > 0.4)
    });
    if wet && inv.held() == Some(Item::FishingRod) && playing(&cursor, &ui, &chat) {
        if mouse.just_pressed(MouseButton::Left) {
            notice.0 = Some("Рыбачить можно только с берега или пирса".into());
        }
        if !matches!(f.phase, Phase::Idle | Phase::Result | Phase::Caught) {
            f.charge = 0.0;
            f.reel();
        }
        return;
    }
    let live = playing(&cursor, &ui, &chat) && inv.held() == Some(Item::FishingRod) && !dead.input_blocked();
    let press = live && mouse.just_pressed(MouseButton::Left);
    match f.phase {
        Phase::Idle => {
            if live && mouse.pressed(MouseButton::Left) && !f.hold {
                f.phase = Phase::Charging;
                f.charge = 0.0;
            }
        }
        Phase::Charging => {
            f.charge = (f.charge + dt / cfg.charge_secs.max(0.05)).min(1.0);
            if !live {
                f.phase = Phase::Idle;
                f.charge = 0.0;
            } else if !mouse.pressed(MouseButton::Left) {
                // Отпустили — заброс по взгляду, скорость от заряда.
                let Ok(cam) = camera.single() else {
                    f.phase = Phase::Idle;
                    return;
                };
                let fwd = cam.forward().as_vec3();
                let dir = (fwd + Vec3::Y * cfg.up_bias).normalize_or(fwd);
                let k = f.charge;
                let speed = cfg.min_speed + (cfg.max_speed - cfg.min_speed) * k * (2.0 - k);
                f.bobber = tip(&rod, cam);
                f.vel = dir * speed;
                f.phase = Phase::Flying;
                f.casts += 1;
                f.timer = 0.0;
                used.write(crate::inventory::ToolUsed { tool: Tool::Rod });
            }
        }
        Phase::Flying if press => f.reel(),
        Phase::Waiting if press => {
            // Подсёк на пробной поклёвке — рыба пугается.
            if f.nibble < NIBBLE_SECS + 0.15 {
                notice.0 = Some("Рано! Это была проба — рыба уплыла".into());
                f.streak = 0;
            }
            f.reel();
        }
        Phase::Bite if press => {
            let night = sky.day < 0.3;
            let near = fish
                .iter()
                .filter(|(_, tf)| tf.translation.distance(f.bobber) < 5.0)
                .map(|(l, _)| l.species)
                .next();
            let (r1, r2) = (f.rng().next(), f.rng().next());
            let rod_luck = f.luck(inv.held_mods());
            // Иногда вместо рыбы — находка (кроме рыбы, заказанной /fish).
            if f.forced.is_none() && f.rng().next() < finds::chance(f.depth, rod_luck) {
                let (r3, r4) = (f.rng().next(), f.rng().next());
                let (item, n) = finds::pick(f.depth, night, f.amber, r3, r4);
                start_game(&mut f, None, 0.0, inv.held_mods());
                f.find = Some((item, n));
                return;
            }
            let (s, mass) = match f.forced.take() {
                Some(s) => {
                    let (lo, hi) = s.info().mass;
                    (s, ((lo + (hi - lo) * r2 * r2) * 100.0).round() / 100.0)
                }
                None => {
                    let luck = (1.0 + 0.2 * f.streak.min(5) as f32) * rod_luck;
                    pick_lucky(f.depth, night, near, luck, f.amber, r1, r2)
                }
            };
            // Ствол держит не любую рыбу.
            let mods = inv.held_mods();
            if mass > mods.max_kg() {
                notice.0 = Some(format!("Сорвалась: {} {mass:.1} кг, а удочка держит до {} кг", s.info().name, mods.max_kg()));
                f.snaps += 1;
                f.reel();
                return;
            }
            start_game(&mut f, Some(s), mass, mods);
        }
        Phase::Game if press => {
            let g = f.game;
            let Some(ch) = g.ch else {
                return;
            };
            let z = zone(g.pos, g.center, &ch);
            if z == 1 && g.tries == 0 {
                // Жёлтая: вторая попытка, зона на новом месте, стрелка чуть быстрее.
                let c = 0.15 + f.rng().next() * 0.7;
                f.game.center = c;
                f.game.tries = 1;
                f.game.ch = Some(Challenge { speed: ch.speed * 1.12, ..ch });
                f.game.flash = 0.0;
                f.game.result = Some(1);
                notice.0 = Some("Почти! Ещё попытка".into());
                return;
            }
            f.game.flash = 0.0;
            f.timer = 0.0;
            if z == 2 {
                // Зелёная: катушка сама подматывает рыбу.
                f.game.perfect = (g.pos - g.center).abs() < ch.green * cfg.perfect_share;
                f.game.result = Some(2);
                f.game.progress = 0.0;
                f.phase = Phase::Reeling;
            } else {
                f.game.result = Some(0);
                f.phase = Phase::Result;
                f.snaps += 1;
            }
        }
        _ => {}
    }
}

/// Мини-игра с учётом удочки: крюк расширяет зелёную зону, вставки замедляют маркер.
fn rod_challenge(s: Species, mass: f32, m: crate::inventory::Mods) -> Challenge {
    let c = challenge(s, mass);
    let green = c.green * m.zone();
    Challenge { green, yellow: c.yellow + green - c.green, speed: c.speed * m.control(), ..c }
}

/// Планка: `s` — рыба, `None` — находка (лёгкая планка `finds::challenge`, её предмет ставит вызвавший).
fn start_game(f: &mut Fishing, s: Option<Species>, mass: f32, mods: crate::inventory::Mods) {
    let c = 0.15 + f.rng().next() * 0.7;
    let zone_dir = if f.rng().next() < 0.5 { -1.0 } else { 1.0 };
    let first = 0.4 + f.rng().next() * 0.6;
    f.catch = s.map(|s| (s, mass));
    f.find = None;
    f.game = Game {
        dir: 1.0,
        center: c,
        ch: Some(s.map_or_else(finds::challenge, |s| rod_challenge(s, mass, mods))),
        zone_dir,
        tension: 0.3,
        next_pull: first,
        ..default()
    };
    f.hook_at = f.bobber;
    f.phase = Phase::Game;
    f.timer = 0.0;
}

/// Полёт поплавка, ожидание, поклёвка, рывки рыбы и итог.
#[allow(clippy::too_many_arguments)]
fn simulate(
    time: Res<Time>,
    inv: Res<Inventory>,
    cfg: Res<FishingConfig>,
    player: Query<&Transform, With<Player>>,
    fish: Query<&Transform, With<LiveFish>>,
    mut f: ResMut<Fishing>,
    mut notice: ResMut<Notice>,
    mut splashes: ResMut<SplashRequests>,
    mut ripples: ResMut<WaterRipples>,
) {
    let dt = time.delta_secs().min(0.05);
    if f.freeze {
        return;
    }
    f.timer += dt;
    let Ok(ptf) = player.single() else {
        return;
    };
    if matches!(f.phase, Phase::Idle | Phase::Charging) {
        return;
    }
    // Убрал удочку или ушёл далеко — леска сматывается.
    let far = f.bobber.distance(ptf.translation) > cfg.max_line;
    if (inv.held() != Some(Item::FishingRod) || far) && !matches!(f.phase, Phase::Result | Phase::Caught) {
        if far {
            notice.0 = Some("Леска оборвалась".into());
            f.snaps += 1;
        }
        f.reel();
        return;
    }
    match f.phase {
        Phase::Flying => {
            f.vel.y -= cfg.gravity * dt;
            let v = f.vel;
            f.bobber += v * dt;
            let p = f.bobber;
            let ground = terrain::surface_y(p.x, p.z);
            // Вода под поплавком: пруд или речка леса, иначе море.
            let (level, amber) = match crate::world::brooks::level_at(p.x, p.z) {
                Some(l) if ground < l - 0.15 => (l, true),
                _ => (WATER_Y, false),
            };
            if p.y <= level && ground < level - 0.15 {
                f.level = level;
                f.amber = amber;
                f.bobber.y = level;
                f.depth = level - ground;
                f.phase = Phase::Waiting;
                f.nibble = 9.0;
                f.next_nibble = 0.8 + f.rng().next() * 1.5;
                splashes.0.push((Vec3::new(p.x, level - 0.05, p.z), 0.25));
                ripples.add(p.xz(), 0.5);
                // Рядом живая рыба или глубоко — клюёт быстрее.
                let near = fish.iter().any(|t| t.translation.distance(p) < 6.0);
                let base = (cfg.bite_min + f.rng().next() * (cfg.bite_max - cfg.bite_min).max(0.0)) * inv.held_mods().wait();
                let k = if near { 0.45 } else { 1.0 } * if f.depth > 3.0 { 0.8 } else { 1.0 };
                f.timer = -(base * k);
                if f.forced.is_some() {
                    f.timer = -0.6;
                }
            } else if p.y <= ground {
                notice.0 = Some("Не в воду — леска смоталась".into());
                f.reel();
            }
        }
        Phase::Waiting => {
            // Пробные поклёвки: поплавок дёргается, но подсекать рано.
            f.nibble += dt;
            f.next_nibble -= dt;
            if f.next_nibble <= 0.0 && f.timer < -0.9 {
                f.nibble = 0.0;
                f.next_nibble = 1.0 + f.rng().next() * 2.2;
                ripples.add(f.bobber.xz(), 0.25);
            }
            if f.timer >= 0.0 {
                f.phase = Phase::Bite;
                f.timer = 0.0;
                let p = f.bobber;
                ripples.add(p.xz(), 0.7);
                splashes.0.push((Vec3::new(p.x, f.water() - 0.05, p.z), 0.15));
            }
        }
        Phase::Bite => {
            if f.timer > cfg.bite_window {
                notice.0 = Some("Не успел подсечь — рыба ушла".into());
                f.phase = Phase::Waiting;
                let wait = 2.0 + f.rng().next() * 4.0;
                f.timer = -wait;
            }
        }
        Phase::Game | Phase::Reeling => {
            let Some(ch) = f.game.ch else {
                return;
            };
            let diff = difficulty(&ch);
            f.game.flash += dt;
            if f.phase == Phase::Game {
                // Стрелка ездит вверх-вниз.
                let mut pos = f.game.pos + f.game.dir * ch.speed * dt;
                if pos > 1.0 {
                    pos = 2.0 - pos;
                    f.game.dir = -1.0;
                } else if pos < 0.0 {
                    pos = -pos;
                    f.game.dir = 1.0;
                }
                f.game.pos = pos.clamp(0.0, 1.0);
                // У редких рыб зелёная зона сама уползает.
                let half = ch.yellow;
                let mut c = f.game.center + f.game.zone_dir * ch.drift * dt;
                if c > 1.0 - half || c < half {
                    f.game.zone_dir = -f.game.zone_dir;
                    c = c.clamp(half, 1.0 - half);
                }
                f.game.center = c;
            } else {
                // Катушка крутится сама и подматывает рыбу.
                // Ствол выше золота подматывает быстрее (`Mods::reel`).
                f.game.progress = (f.game.progress + dt * inv.held_mods().reel() / cfg.reel_secs.max(0.1)).min(1.0);
                f.game.spin += dt * cfg.reel_spin;
            }
            // Рывки рыбы (для вида): удилище и поплавок дёргаются в сторону.
            f.game.next_pull -= dt;
            if f.game.next_pull <= 0.0 {
                let (a, b, side) = (f.rng().next(), f.rng().next(), f.rng().next());
                let (lo, hi) = cfg.pull_every;
                let k = if f.phase == Phase::Reeling { 0.5 } else { 1.0 };
                f.game.next_pull = (lo + (hi - lo) * a) * k / diff.powf(0.3);
                f.game.pull = 0.6 + 0.4 * b;
                f.game.pull_dir = if side < 0.5 { -1.0 } else { 1.0 };
                ripples.add(f.bobber.xz(), 0.45);
                splashes.0.push((Vec3::new(f.bobber.x, f.water() - 0.05, f.bobber.z), 0.12));
            }
            f.game.pull = (f.game.pull - dt * 2.5).max(0.0);
            let base = if f.phase == Phase::Reeling { 0.55 } else { 0.3 };
            f.game.tension = base + f.game.pull * 0.35;
            // Поплавок тащится к игроку с подмоткой и дёргается в сторону рывка.
            let to_player = (ptf.translation - f.hook_at).with_y(0.0);
            let side = to_player.normalize_or(Vec3::X).cross(Vec3::Y);
            let k = f.game.progress * f.game.progress * (3.0 - 2.0 * f.game.progress);
            let want = f.hook_at
                + to_player.normalize_or_zero() * (to_player.length() - 2.5).max(0.0) * 0.7 * k
                + side * f.game.pull_dir * f.game.pull * 0.5;
            let wet = if f.amber { crate::world::brooks::level_at(want.x, want.z).is_some() } else { crate::water::is_sea(want.x, want.z) };
            if wet {
                let b = f.bobber;
                let level = f.water();
                f.bobber = b.lerp(Vec3::new(want.x, level, want.z), 1.0 - (-6.0 * dt).exp());
            }
            if f.phase == Phase::Reeling && f.game.progress >= 1.0 {
                f.game.flash = 0.0;
                f.phase = Phase::Caught;
                f.timer = 0.0;
                splashes.0.push((Vec3::new(f.bobber.x, f.water() - 0.05, f.bobber.z), 0.3));
                ripples.add(f.bobber.xz(), 0.8);
            }
        }
        Phase::Result => {
            f.game.flash += dt;
            if f.timer < 0.7 {
                return;
            }
            notice.0 = Some(if f.streak >= 2 {
                format!("Сорвалась! Серия {} прервана", f.streak)
            } else {
                "Рыба ушла!".to_string()
            });
            f.streak = 0;
            f.reel();
        }
        Phase::Caught => f.game.flash += dt,
        Phase::Idle | Phase::Charging => {}
    }
}

/// Пойманная рыба высокой дугой вылетает из воды и шлёпается на землю рядом с игроком
/// (справа впереди), поднимает песок, бьётся на боку, потом идёт в инвентарь или в корзину.
/// Куда упадёт — `landing_spot`.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn fly_catch(
    mut commands: Commands,
    cfg: Res<FishingConfig>,
    assets: Option<Res<life::FishAssets>>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    player: Query<&Transform, (With<Player>, Without<FlyingFish>)>,
    mut flying: Query<(Entity, &mut Transform), (With<FlyingFish>, Without<Player>)>,
    mut f: ResMut<Fishing>,
    mut notice: ResMut<Notice>,
    mut gain: MessageWriter<Gain>,
    mut baskets: Query<(&mut Basket, &Transform), (Without<Player>, Without<FlyingFish>)>,
    (mut debris, mut mats, mut landed): (ResMut<crate::mining::debris::DebrisAssets>, ResMut<Assets<StandardMaterial>>, Local<bool>),
    (mut meshes, mut seen, mut finds_look): (ResMut<Assets<Mesh>>, ResMut<crate::books::Discovered>, Local<FindLook>),
) {
    if f.phase != Phase::Caught {
        *landed = false;
        for (e, _) in &flying {
            commands.entity(e).despawn();
        }
        return;
    }
    let (Ok(cam), Ok(ptf), Some(what)) = (camera.single(), player.single(), f.hooked()) else {
        return;
    };
    let bob = f.bobber;
    let start = *f.fly.get_or_insert_with(|| (bob, landing_spot(ptf.translation, cam.forward().as_vec3(), cam.right().as_vec3())));
    let end = start.1;
    let fly_t = (f.timer / cfg.catch_secs.max(0.05)).min(1.0);
    let mut pos = arc_pos(start.0, end, fly_t);
    let along = Vec3::new(end.x - start.0.x, 0.0, end.z - start.0.z).normalize_or(Vec3::X);
    let rot = if fly_t < 1.0 {
        // В полёте кувыркается и машет хвостом.
        let flap = (f.timer * 22.0).sin() * 0.5;
        lying(along) * Quat::from_rotation_y(fly_t * std::f32::consts::TAU * 1.5) * Quat::from_rotation_z(flap)
    } else {
        // На земле: лежит на боку, подпрыгивает и бьёт хвостом, всё слабее.
        let t = f.timer - cfg.catch_secs;
        let fade = (1.0 - t / cfg.show_secs.max(0.1)).clamp(0.0, 1.0);
        pos.y += (t * 11.0).sin().abs() * 0.14 * fade * fade;
        if !*landed {
            *landed = true;
            crate::sound::play_at(crate::sound::SfxId::Drop, end);
            let mut rng = crate::mining::debris::Rng(0xF15A ^ (f.timer.to_bits() as u64) << 7);
            let sand = crate::world::terrain::node_color(end.x.round() as i32, end.z.round() as i32, end.y, 1.0);
            let colors = [sand, sand.map(|c| c * 0.85), sand.map(|c| (c * 1.1).min(1.0))];
            debris.flakes(&mut commands, &mut mats, &mut rng, end, Vec3::Y, &colors, 14, (0.015, 0.035));
        }
        lying(along) * Quat::from_rotation_z((t * 24.0).sin() * 0.45 * fade) * Quat::from_rotation_y((t * 11.0).sin() * 0.3 * fade)
    };
    let scale = Vec3::splat(0.75 + 0.25 * fly_t);
    match flying.iter_mut().next() {
        Some((_, mut tf)) => *tf = Transform { translation: pos, rotation: rot, scale },
        None => match what {
            Hooked::Fish(s, _) => {
                if let Some(a) = assets.as_ref()
                    && let Some(mesh) = a.meshes.get(&s)
                {
                    commands.spawn((
                        FlyingFish,
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(a.mat.clone()),
                        Transform { translation: pos, rotation: rot, scale },
                        NotShadowCaster,
                    ));
                }
            }
            Hooked::Find(item, _) => {
                // Модель предмета как в руке, размером с ладонь; меш строится один раз на вид.
                let (mesh, k, mat) = finds_look.get(item, &mut meshes, &mut mats);
                commands.spawn((
                    FlyingFish,
                    Mesh3d(mesh),
                    MeshMaterial3d(mat),
                    Transform { translation: pos, rotation: rot, scale: scale * k },
                    NotShadowCaster,
                ));
            }
        },
    }
    if f.timer < cfg.catch_secs + cfg.show_secs {
        return;
    }
    let (s, mass) = match what {
        Hooked::Fish(s, mass) => (s, mass),
        Hooked::Find(item, n) => {
            gain.write(Gain { item, count: n, at: end, wear: 0, mods: None });
            crate::level::earn(crate::level::FIND);
            for (e, _) in &flying {
                commands.entity(e).despawn();
            }
            f.reel();
            return;
        }
    };
    // Идеально — рыба тяжелее на четверть.
    let perfect = f.game.perfect;
    let mass = if perfect { (mass * 1.25 * 100.0).round() / 100.0 } else { mass };
    f.streak += 1;
    let best = f.log.get(&s).copied();
    f.log.insert(s, best.map_or(mass, |b| b.max(mass)));
    f.card = Some(Card {
        species: s,
        mass,
        new: best.is_none(),
        record: best.is_some_and(|b| mass > b),
        perfect,
        streak: f.streak,
        age: 0.0,
    });
    let info = s.info();
    crate::level::earn(crate::level::FISH[info.rarity as usize]);
    let text = format!("Поймал: {} · {:.2} кг · {}", info.name, mass, info.rarity.name());
    // Ближайшая корзина рядом с игроком забирает улов.
    let basket = baskets
        .iter_mut()
        .filter(|(_, t)| t.translation.distance(ptf.translation) < BASKET_RANGE)
        .min_by(|a, b| a.1.translation.distance(ptf.translation).total_cmp(&b.1.translation.distance(ptf.translation)));
    match basket {
        Some((mut b, _)) => {
            b.put(s);
            // Улов в корзине тоже пойман: в бестиарий сразу, а не когда вынут.
            seen.0.insert(Item::Fish(s));
            notice.0 = Some(format!("{text} → в корзину ({})", b.count()));
        }
        None => {
            gain.write(Gain { item: Item::Fish(s), count: 1, at: end, wear: 0, mods: None });
            notice.0 = Some(text);
        }
    }
    for (e, _) in &flying {
        commands.entity(e).despawn();
    }
    f.reel();
    f.recheck();
}

/// Модели находок в полёте: меш и масштаб по виду, общий материал (цвета в вершинах).
#[derive(Default)]
struct FindLook {
    meshes: HashMap<Item, (Handle<Mesh>, f32)>,
    mat: Option<Handle<StandardMaterial>>,
}

impl FindLook {
    fn get(&mut self, item: Item, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>) -> (Handle<Mesh>, f32, Handle<StandardMaterial>) {
        let mat = self
            .mat
            .get_or_insert_with(|| mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.6, reflectance: 0.3, ..default() }))
            .clone();
        let (mesh, k) = self.meshes.entry(item).or_insert_with(|| {
            use bevy::mesh::VertexAttributeValues;
            let m = crate::hands::models::item(item);
            let ext = match m.attribute(Mesh::ATTRIBUTE_POSITION) {
                Some(VertexAttributeValues::Float32x3(p)) if !p.is_empty() => {
                    let (lo, hi) = p.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), v| (lo.min(Vec3::from(*v)), hi.max(Vec3::from(*v))));
                    (hi - lo).max_element()
                }
                _ => 0.0,
            };
            (meshes.add(m), if ext > 1e-3 { 0.35 / ext } else { 1.0 })
        });
        (mesh.clone(), *k, mat)
    }
}

/// Награды бестиария рыб: после улова (`Fishing::recheck`) — все положенные и ещё не выданные (`finds::due`).
/// Старое сохранение с собранным бестиарием получит их на первом же улове.
fn bestiary_rewards(
    time: Res<Time>,
    seen: Res<crate::books::Discovered>,
    mut f: ResMut<Fishing>,
    mut notice: ResMut<Notice>,
    mut gain: MessageWriter<Gain>,
    mut sfx: MessageWriter<crate::sound::Sfx>,
    player: Query<&Transform, With<Player>>,
) {
    let Some(t) = f.recheck else {
        return;
    };
    let t = t - time.delta_secs();
    if t > 0.0 {
        f.recheck = Some(t);
        return;
    }
    f.recheck = None;
    let Ok(ptf) = player.single() else {
        return;
    };
    let (due, bits) = finds::due(seen.fish(), f.rewards);
    f.rewards = bits;
    let Some(last) = due.last() else {
        return;
    };
    for m in &due {
        for &(item, count) in m.gifts {
            gain.write(Gain { item, count, at: ptf.translation + Vec3::Y, wear: 0, mods: None });
        }
        crate::level::earn(m.xp);
    }
    let gifts: Vec<String> = last.gifts.iter().map(|(i, n)| format!("{} ×{n}", i.name())).collect();
    notice.0 = Some(if last.pct == 100 {
        format!("Бестиарий рыб собран! Мастер-рыболов: удача +10% навсегда · {}", gifts.join(", "))
    } else {
        format!("Бестиарий рыб {}%: награда — {}", last.pct, gifts.join(", "))
    });
    sfx.write(crate::sound::Sfx::here(crate::sound::SfxId::LevelTen));
}

/// Куда падает пойманная рыба: на землю справа впереди игрока, ~1,3 м от ног.
pub fn landing_spot(feet: Vec3, forward: Vec3, right: Vec3) -> Vec3 {
    let f = Vec3::new(forward.x, 0.0, forward.z).normalize_or(Vec3::NEG_Z);
    let r = Vec3::new(right.x, 0.0, right.z).normalize_or(Vec3::X);
    // Высота земли: рельеф, а если игрок стоит на блоках или под землёй — уровень его ног.
    let ground = |p: Vec3| {
        let y = crate::world::terrain::surface_y(p.x, p.z);
        if (y - feet.y).abs() > 1.2 { feet.y } else { y }
    };
    let mut p = feet + f * 1.1 + r * 0.7;
    // Не в воду: если там вода, ближе к ногам.
    if ground(p) < crate::water::WATER_Y {
        p = feet + f * 0.6 + r * 0.4;
    }
    p.y = ground(p) + 0.06;
    p
}

/// Точка дуги полёта пойманной рыбы (`t` 0..1): по земле равномерно, по высоте парабола.
fn arc_pos(from: Vec3, to: Vec3, t: f32) -> Vec3 {
    from.lerp(to, t) + Vec3::Y * 4.0 * t * (1.0 - t) * (1.5 + from.distance(to) * 0.18)
}

/// Рыба лежит на боку: бок (ось Z модели) смотрит вверх, длина (ось Y модели) вдоль `along`.
fn lying(along: Vec3) -> Quat {
    let d = Vec3::new(along.x, 0.0, along.z).normalize_or(Vec3::Z);
    Quat::from_mat3(&Mat3::from_cols(d.cross(Vec3::Y), d, Vec3::Y))
}

/// Пока рыбачим, рука не машет и колесо не листает хотбар. После сматывания — пока не отпустят ЛКМ.
fn lock(mouse: Res<ButtonInput<MouseButton>>, mut f: ResMut<Fishing>, mut hand: ResMut<HandLock>) {
    if f.hold && !mouse.pressed(MouseButton::Left) {
        f.hold = false;
    }
    let want = f.phase != Phase::Idle || f.hold;
    if hand.0 != want {
        hand.0 = want;
    }
}

/// Поплавок качается на воде (на поклёвке ныряет), леска провисает от кончика удочки.
/// Толщина лески — не меньше пикселя картинки на любом расстоянии; цвет и толщина — от натяжения.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn draw_line(
    time: Res<Time>,
    f: Res<Fishing>,
    cfg: Res<FishingConfig>,
    rod: Res<RodTip>,
    line_mat: Res<LineMat>,
    water: Res<crate::water::WaterSettings>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut bobber: Query<(&mut Transform, &mut Visibility), (With<Bobber>, Without<LineSeg>)>,
    mut segs: Query<(&LineSeg, &mut Transform, &mut Visibility), Without<Bobber>>,
) {
    let (Ok(cam), Ok((mut btf, mut bvis))) = (camera.single(), bobber.single_mut()) else {
        return;
    };
    let show = !matches!(f.phase, Phase::Idle | Phase::Charging);
    let vis = if show { Visibility::Inherited } else { Visibility::Hidden };
    bvis.set_if_neq(vis);
    for (_, _, mut v) in &mut segs {
        v.set_if_neq(vis);
    }
    if !show {
        return;
    }
    let t = time.elapsed_secs();
    let mut p = f.bobber + Vec3::Y * f.lift(&water, &time);
    match f.phase {
        Phase::Waiting if f.nibble < NIBBLE_SECS => {
            p.y -= (f.nibble / NIBBLE_SECS * std::f32::consts::PI).sin() * 0.07;
        }
        Phase::Waiting => p.y += (t * 2.4).sin() * 0.025,
        Phase::Bite => p.y -= 0.14 + (t * 30.0).sin().abs() * 0.05,
        Phase::Game | Phase::Reeling => p.y -= 0.1 + (t * 9.0).sin() * 0.03 + f.game.pull * 0.08,
        Phase::Result => p.y -= 0.05,
        _ => {}
    }
    btf.translation = p;
    let a = tip(&rod, cam);
    // Пока рыба летит и бьётся на земле, леска тянется к ней.
    let b = match (f.phase, f.fly) {
        (Phase::Caught, Some((s, e))) => arc_pos(s, e, (f.timer / cfg.catch_secs.max(0.05)).min(1.0)),
        _ => p + Vec3::Y * 0.06,
    };
    let tension = f.tension();
    // Провис: в полёте и на воде висит, при натяжении леска прямая.
    let sag = match f.phase {
        Phase::Flying => 0.05,
        Phase::Game | Phase::Reeling | Phase::Caught => 0.08 * (1.0 - tension).max(0.0),
        Phase::Result => 0.25,
        _ => 0.12,
    } * a.distance(b);
    // Провис как у цепной линии: x·(1−x) с поправкой, чтобы низ был ближе к поплавку.
    let point = |k: f32| a.lerp(b, k) - Vec3::Y * sag * 4.0 * k * (1.0 - k) * (1.0 + 0.3 * (k - 0.5));
    // Цвет: светлая → оранжевая → красная с натяжением.
    let c = if tension < 0.5 {
        let u = tension / 0.5;
        [1.0, 0.96 - 0.3 * u, 0.82 - 0.6 * u]
    } else {
        let u = (tension - 0.5) / 0.5;
        [1.0, 0.66 - 0.46 * u, 0.22 - 0.1 * u]
    };
    if let Some(mut m) = mats.get_mut(&line_mat.0) {
        let want = Color::srgb(c[0], c[1], c[2]);
        if m.base_color != want {
            m.base_color = want;
        }
    }
    // Пиксель картинки на расстоянии d: 2·d·tan(fov/2)/высота.
    let px_per_m = 2.0 * (crate::player::FOV_DEGREES.to_radians() * 0.5).tan() / crate::pixel::size().y.max(1) as f32;
    let eye = cam.translation();
    for (seg, mut tf, _) in &mut segs {
        let (k0, k1) = (seg.0 as f32 / LINE_SEGS as f32, (seg.0 + 1) as f32 / LINE_SEGS as f32);
        let (p0, p1) = (point(k0), point(k1));
        let len = p0.distance(p1).max(0.001);
        let mid = (p0 + p1) / 2.0;
        let w = (0.01 + tension * 0.012).max(mid.distance(eye) * px_per_m * 1.05);
        *tf = Transform::from_translation(mid)
            .looking_at(p1, if (p1 - p0).normalize_or(Vec3::Y).y.abs() > 0.99 { Vec3::X } else { Vec3::Y })
            .with_scale(Vec3::new(w, w, len));
    }
}

/// Кольцо на воде пульсирует вокруг поплавка, на поклёвке — оранжевое и шире.
fn draw_ring(
    time: Res<Time>,
    f: Res<Fishing>,
    mats: Res<RingMats>,
    water: Res<crate::water::WaterSettings>,
    mut ring: Query<(&mut Transform, &mut Visibility, &mut MeshMaterial3d<StandardMaterial>), With<BobberRing>>,
) {
    let Ok((mut tf, mut vis, mut mat)) = ring.single_mut() else {
        return;
    };
    let on = matches!(f.phase, Phase::Waiting | Phase::Bite | Phase::Game | Phase::Reeling);
    vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
    if !on {
        return;
    }
    let t = time.elapsed_secs();
    let bite = f.phase != Phase::Waiting;
    let want = if bite { &mats.bite } else { &mats.calm };
    if mat.0 != *want {
        mat.0 = want.clone();
    }
    let k = (t * if bite { 3.0 } else { 0.8 }).fract();
    let r = if bite { 0.25 + k * 0.6 } else { 0.2 + k * 0.35 };
    *tf = Transform::from_translation(Vec3::new(f.bobber.x, f.water() + f.lift(&water, &time) + 0.02, f.bobber.z))
        .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
        .with_scale(Vec3::new(r, r, 1.0));
}

fn restore_baskets(
    mut commands: Commands,
    mut msgs: MessageReader<SpawnBasket>,
    mut net: MessageReader<NetSpawnBasket>,
    assets: Option<Res<BasketAssets>>,
) {
    let Some(assets) = assets else {
        return;
    };
    // Пришедшая из сети корзина ставится сразу со своим номером (`net::sync_drops`).
    let list: Vec<(SpawnBasket, Option<u64>)> = msgs.read().map(|m| (m.clone(), None)).chain(net.read().map(|n| (n.basket.clone(), Some(n.id)))).collect();
    for (m, id) in list {
        let mut e = commands.spawn((
            Basket { fish: m.fish.clone() },
            Mesh3d(assets.mesh.clone()),
            MeshMaterial3d(assets.mat.clone()),
            Transform::from_translation(m.at)
                .with_rotation(Quat::from_rotation_y(m.yaw))
                .with_scale(Vec3::splat(BASKET_SCALE)),
        ));
        if let Some(id) = id {
            e.insert(NetBasket(id));
        }
    }
}

/// Корзина в руке, ПКМ — поставить на землю перед собой (на суше или на мелководье).
#[allow(clippy::too_many_arguments)]
fn place_basket(
    mut commands: Commands,
    mouse: Res<ButtonInput<MouseButton>>,
    (captured, ui, chat): (Res<crate::player::MouseCaptured>, Res<crate::inventory::InventoryUi>, Res<crate::chat::ChatState>),
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    assets: Res<BasketAssets>,
    mut inv: ResMut<Inventory>,
    mut notice: ResMut<Notice>,
) {
    // Ставится на ПКМ, как все постройки.
    let Ok(cam) = camera.single() else { return };
    let go = mouse.just_pressed(MouseButton::Right) && captured.0 && !ui.open && !chat.open;
    if !go || inv.held() != Some(Item::FishBasket) {
        return;
    }
    {
        let o = cam.translation();
        let dir = cam.forward().as_vec3();
        // Точка на земле по взгляду, иначе в 1,4 м перед собой.
        let mut at = None;
        let mut t = 0.3;
        while t < crate::drops::REACH {
            let q = o + dir * t;
            if q.y < terrain::surface_y(q.x, q.z) {
                at = Some(q);
                break;
            }
            t += 0.05;
        }
        let at = at.unwrap_or_else(|| o + dir.with_y(0.0).normalize_or(Vec3::NEG_Z) * 1.4);
        let ground = terrain::surface_y(at.x, at.z);
        if ground < WATER_Y - 0.4 {
            notice.0 = Some("Корзину — на берег или мелководье".into());
            return;
        }
        let sel = inv.selected;
        inv.slots[sel] = None;
        let to = (o - at).with_y(0.0);
        let yaw = to.x.atan2(to.z);
        commands.spawn((
            Basket::default(),
            Mesh3d(assets.mesh.clone()),
            MeshMaterial3d(assets.mat.clone()),
            Transform::from_xyz(at.x, ground - assets.bottom * BASKET_SCALE, at.z)
                .with_rotation(Quat::from_rotation_y(yaw))
                .with_scale(Vec3::splat(BASKET_SCALE)),
        ));
        notice.0 = Some("Корзина стоит: улов рядом попадёт в неё".into());
    }
}

fn aim_basket(
    inv: Res<Inventory>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    baskets: Query<(Entity, &Basket, &Transform)>,
    mut interact: ResMut<Interact>,
) {
    let Ok(cam) = camera.single() else {
        return;
    };
    for (e, b, tf) in &baskets {
        if let Some(d) = ray_hit(cam, tf.translation + Vec3::Y * 0.2, 0.45) {
            let n = b.count();
            let text = if let Some(Item::Fish(s)) = inv.held() {
                format!("[E] Положить в корзину: {} (Shift — всю стопку) · в ней {n}", s.info().name)
            } else if n > 0 {
                format!("[E] Корзина: {n} рыб — забрать улов")
            } else {
                "[E] Забрать корзину".to_string()
            };
            interact.offer(e, d, text);
        }
    }
}

#[allow(clippy::too_many_arguments)]
/// E по корзине: забрать улов (сколько влезет), пустую — забрать саму корзину.
fn use_basket(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<Interact>,
    mut inv: ResMut<Inventory>,
    ui: Res<InventoryUi>,
    chat: Res<ChatState>,
    mut baskets: Query<(&mut Basket, &Transform, Option<&NetBasket>)>,
    mut gain: MessageWriter<Gain>,
    mut ask: ResMut<crate::net::sync_drops::Ask>,
) {
    if !keys.just_pressed(KeyCode::KeyE) || ui.open || chat.open {
        return;
    }
    let Some(e) = interact.target else {
        return;
    };
    let Ok((mut b, tf, net)) = baskets.get_mut(e) else {
        return;
    };
    // Общая корзина в сети: гость забирает через хоста, достаётся одному (`net::sync_drops`).
    let remote = net.filter(|_| ask.remote).map(|n| n.0);
    let at = tf.translation + Vec3::Y * 0.3;
    // Рыба в руке: E кладёт её в корзину.
    if let Some(Item::Fish(s)) = inv.held() {
        let sel = inv.selected;
        let all = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        if let Some(stack) = crate::drops::take(&mut inv.slots[sel], all) {
            for _ in 0..stack.count {
                b.put(s);
            }
        }
        return;
    }
    if b.fish.is_empty() {
        if inv.room_left(Item::FishBasket, 1) == 0 {
            if let Some(id) = remote {
                ask.fish(id, Vec::new(), true);
                return;
            }
            gain.write(Gain {
                item: Item::FishBasket,
                count: 1,
                at,
                wear: 0,
                mods: None,
            });
            commands.entity(e).despawn();
        }
        return;
    }
    // Считаем место с учётом того, что уже отдали в этом нажатии.
    let mut probe = inv.copy();
    let mut want = Vec::new();
    for f in b.fish.iter_mut() {
        let left = probe.add(Item::Fish(f.0), f.1);
        let n = f.1 - left;
        if remote.is_some() {
            if n > 0 {
                want.push((f.0, n));
            }
            continue;
        }
        if n > 0 {
            gain.write(Gain {
                item: Item::Fish(f.0),
                count: n,
                at,
                wear: 0,
                mods: None,
            });
        }
        f.1 = left;
    }
    if let Some(id) = remote {
        if !want.is_empty() {
            ask.fish(id, want, false);
        }
        return;
    }
    b.fish.retain(|f| f.1 > 0);
}

/// Команды чата: /fish [id] — сразу мини-игра, /fishes — живые рыбы рядом.
#[allow(clippy::too_many_arguments)]
fn commands_in(
    time: Res<Time>,
    mut cmds: MessageReader<ChatCommand>,
    mut chat: ResMut<ChatState>,
    mut f: ResMut<Fishing>,
    player: Query<&Transform, With<Player>>,
    fish: Query<(&LiveFish, &Transform)>,
) {
    let now = time.elapsed_secs();
    for ChatCommand(c) in cmds.read() {
        let parts: Vec<&str> = c.split_whitespace().collect();
        match parts.as_slice() {
            ["fish", rest @ ..] => {
                // /fish find [id предмета] … — находка вместо рыбы (без id — случайная).
                let (find, rest) = match rest {
                    ["find", tail @ ..] => {
                        let (a, b) = (f.rng().next(), f.rng().next());
                        let item = tail.first().and_then(|id| Item::from_id(id)).map(|i| (i, 1));
                        (Some(item.unwrap_or_else(|| finds::pick(5.0, false, false, a, b))), tail)
                    }
                    _ => (None, rest),
                };
                let s = match rest.first() {
                    _ if find.is_some() => Species::Sardine,
                    Some(id) => match Species::ALL.into_iter().find(|s| s.info().id == *id) {
                        Some(s) => s,
                        None => {
                            let ids: Vec<_> = Species::ALL.iter().map(|s| s.info().id).collect();
                            chat.reply(format!("Какая рыба? {}", ids.join(" ")), now);
                            continue;
                        }
                    },
                    None => {
                        let (a, b) = (f.rng().next(), f.rng().next());
                        pick(5.0, false, None, a, b).0
                    }
                };
                let (lo, hi) = s.info().mass;
                if let Ok(p) = player.single() {
                    f.bobber = p.translation + p.rotation * Vec3::new(0.0, 0.0, -6.0);
                    f.bobber.y = WATER_Y;
                }
                f.depth = 5.0;
                start_game(&mut f, find.is_none().then_some(s), (lo + hi) / 2.0, default());
                f.find = find;
                match rest.get(1..) {
                    // /fish <id> win — сразу «идеальный» улов: рыба летит к игроку.
                    Some(["win", ..]) => {
                        f.game.result = Some(2);
                        f.game.perfect = true;
                        f.phase = Phase::Caught;
                        f.timer = 0.0;
                    }
                    // /fish <id> land <с> — застыть в полёте/на земле через столько секунд после поимки.
                    Some(["land", t, ..]) => {
                        f.game.result = Some(2);
                        f.phase = Phase::Caught;
                        f.timer = t.parse().unwrap_or(1.2);
                        f.freeze = true;
                    }
                    // /fish <id> bar <стрелка> — застыть на планке; /fish <id> reel <подмотка> —
                    // застыть, пока катушка тянет рыбу (для снимков).
                    Some(["bar", p, ..]) => {
                        f.game.pos = p.parse().unwrap_or(0.5);
                        f.game.next_pull = 999.0;
                        f.freeze = true;
                    }
                    Some(["reel", p, ..]) => {
                        f.game.result = Some(2);
                        f.game.progress = p.parse().unwrap_or(0.5);
                        f.game.tension = 0.7;
                        f.game.next_pull = 999.0;
                        f.game.pull = 0.6;
                        f.game.pull_dir = 1.0;
                        f.game.spin = 2.0;
                        f.phase = Phase::Reeling;
                        f.freeze = true;
                    }
                    _ => {}
                }
                let what = match find {
                    Some((i, n)) => format!("находка {} ×{n}", i.name()),
                    None => s.info().name.to_string(),
                };
                chat.reply(format!("Клюёт: {what}"), now);
            }
            // /rod charge 0.8 | /rod wait | /rod bite — застыть в фазе (для снимков).
            ["rod", what, rest @ ..] => {
                if let Ok(p) = player.single() {
                    f.bobber = p.translation + p.rotation * Vec3::new(0.0, 0.0, -7.0);
                    f.bobber.y = WATER_Y;
                }
                match *what {
                    "charge" => {
                        f.phase = Phase::Charging;
                        f.charge = rest.first().and_then(|v| v.parse().ok()).unwrap_or(0.8);
                    }
                    "bite" => f.phase = Phase::Bite,
                    _ => {
                        f.phase = Phase::Waiting;
                        f.nibble = 9.0;
                    }
                }
                f.freeze = true;
            }
            ["fishes", ..] => {
                let Ok(p) = player.single() else {
                    continue;
                };
                let mut list: Vec<(f32, Species)> = fish
                    .iter()
                    .map(|(l, t)| (t.translation.distance(p.translation), l.species))
                    .collect();
                list.sort_by(|a, b| a.0.total_cmp(&b.0));
                let near: Vec<String> = list
                    .iter()
                    .take(5)
                    .map(|(d, s)| format!("{} {:.0} м", s.info().name, d))
                    .collect();
                chat.reply(format!("Рыб рядом: {}. {}", list.len(), near.join(", ")), now);
            }
            _ => {}
        }
    }
}
