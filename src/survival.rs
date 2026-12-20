//! Выживание (контент-апдейт, этап 2): голод, здоровье, кислород и урон.
//!
//! - Голод тратится всегда понемногу, сильнее на бегу и вплавь, за каждый прыжок и удар
//!   инструментом (`player::Exertion`, `viewmodel::bridge::StrikeLanded`).
//! - Здоровье восстанавливается при голоде от `regen_above` (80%), на нуле голода — урон.
//! - Падение: удар о землю быстрее `fall_safe` ранит.
//! - Кислород тратится, пока глаза под водой (`water::Underwater`), на нуле — удушье.
//!
//! Любой урон — сообщение `Damage` (его пишут и другие модули, например обвал в шахте).
//! `apply_damage` единственный уменьшает здоровье и запоминает причину в `LastHit`;
//! смерть (health = 0) замечает `death_system`. Пока идёт смерть, урон не проходит.
//! Настройки — assets/config/survival.ron (перечитывается на ходу).

use crate::hud::Vitals;
use bevy::prelude::*;
use serde::Deserialize;
use std::time::SystemTime;

const FILE: &str = "config/survival.ron";
const EMBEDDED: &str = include_str!("../assets/config/survival.ron");

#[derive(Resource, Deserialize, Clone, Debug, PartialEq)]
pub struct SurvivalConfig {
    pub hunger_base_per_min: f32,
    pub hunger_sprint_per_min: f32,
    pub hunger_swim_per_min: f32,
    pub hunger_per_jump: f32,
    pub hunger_per_strike: f32,
    pub regen_above: f32,
    pub regen_per_sec: f32,
    pub starve_damage: f32,
    pub starve_every: f32,
    pub fall_safe: f32,
    pub fall_per_speed: f32,
    pub oxygen_drain_per_sec: f32,
    pub oxygen_refill_per_sec: f32,
}

impl SurvivalConfig {
    fn load() -> SurvivalConfig {
        let path = crate::assets_dir().join(FILE);
        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| ron::from_str(&s).map_err(|e| e.to_string())) {
            Ok(c) => c,
            Err(e) => {
                warn!("{}: {e}", path.display());
                Self::embedded()
            }
        }
    }

    fn embedded() -> SurvivalConfig {
        ron::from_str(EMBEDDED).expect("встроенный survival.ron разбирается")
    }
}

/// Отчего урон (и смерть, если он последний).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
pub enum DamageCause {
    /// Существо убило одним ударом (существ пока нет: только хук).
    OneShot,
    /// Обвал в шахте: засыпало камнем.
    CaveIn,
    Starvation,
    Suffocation,
    Fall,
    /// Кевин: удар пасти (сразу насмерть), отброс при промахе, касание тела.
    Kevin,
    /// Серный ручей в Серных Пещерах.
    Sulfur,
    /// Рыба-таран в подводных туннелях.
    RamFish,
    Other,
    /// Попытка ударить хомячка (`critters::hamster`): сразу насмерть.
    Hamster,
    /// Укус злой пчелы (`critters::bees`).
    Bee,
    /// Удар другого игрока (`net::pvp`).
    Player,
}

/// Урон игроку. `amount` = `f32::INFINITY` — убить сразу.
#[derive(Message, Clone, Copy, Debug)]
pub struct Damage {
    pub amount: f32,
    pub cause: DamageCause,
}

impl Damage {
    pub fn kill(cause: DamageCause) -> Self {
        Damage { amount: f32::INFINITY, cause }
    }
}

/// Причина последнего урона (для смерти). `None` — здоровье обнулили иначе (команда).
#[derive(Resource, Default, Debug)]
pub struct LastHit(pub Option<DamageCause>);

pub struct SurvivalPlugin;

impl Plugin for SurvivalPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(SurvivalConfig::load())
            .init_resource::<LastHit>()
            .add_message::<Damage>()
            .add_systems(
                Update,
                (
                    reload,
                    // После движения: Exertion этого кадра уже записан.
                    tick.run_if(crate::menu::playing).after(crate::player::PlayerSystems::Move),
                    apply_damage,
                    commands_in,
                )
                    .chain()
                    .in_set(SurvivalSystems),
            );
    }
}

/// Траты и урон этого кадра: death_system идёт после них.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SurvivalSystems;

fn reload(time: Res<Time>, mut commands: Commands, mut next: Local<f32>, mut stamp: Local<Option<SystemTime>>) {
    if time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 1.0;
    let Ok(m) = std::fs::metadata(crate::assets_dir().join(FILE)).and_then(|m| m.modified()) else {
        return;
    };
    if stamp.is_some_and(|s| s != m) {
        commands.insert_resource(SurvivalConfig::load());
        info!("survival.ron перечитан");
    }
    *stamp = Some(m);
}

/// Что накопилось за кадр: в чистую функцию, чтобы проверять тестами.
#[derive(Clone, Copy, Debug, Default)]
pub struct Activity {
    pub dt: f32,
    pub sprinting: bool,
    pub swimming: bool,
    pub jumps: u32,
    pub strikes: u32,
    pub landed: Option<f32>,
    pub head_under: bool,
    /// Кислорода в секунду от пузырей источника (0 — их нет).
    pub plume: f32,
    /// Здоровья в секунду от места (святилище Царь-Древа): лечит и голодного.
    pub heal: f32,
    /// Хардкор: жажда и стамина.
    pub hardcore: bool,
}

/// Внутренние часы выживания (накопитель урона от голода).
#[derive(Default, Debug)]
pub struct Clock {
    starve: f32,
    /// Отдых после последней траты сил, с.
    rest: f32,
    parched: f32,
}

/// Хардкор: сил на прыжок, трата бега и восстановление в секунду.
pub const JUMP_STAMINA: f32 = 9.0;
const SPRINT_STAMINA: f32 = 11.0;
/// Восполняется вдвое дольше, чем было (16/с): от нуля до полной ~12 с.
const REST_STAMINA: f32 = 8.0;
/// Жажда: в минуту, бег добавляет, прыжок.
const THIRST: (f32, f32, f32) = (3.2, 3.0, 0.12);

fn hardcore(v: &mut Vitals, a: &Activity, clock: &mut Clock, every: f32, damage: f32, out: &mut Vec<Damage>) {
    let effort = if a.sprinting { SPRINT_STAMINA * a.dt } else { 0.0 } + a.jumps as f32 * JUMP_STAMINA;
    if effort > 0.0 {
        clock.rest = 0.0;
        v.stamina = (v.stamina - effort).max(0.0);
    } else {
        clock.rest += a.dt;
        if clock.rest > 0.7 {
            // Голодный и пересохший отдыхает медленнее.
            let k = if v.thirst <= 0.0 || v.hunger <= 0.0 { 0.4 } else { 1.0 };
            v.stamina = (v.stamina + REST_STAMINA * k * a.dt).min(v.max_stamina);
        }
    }
    if v.stamina <= 0.5 {
        v.tired = true;
    } else if v.stamina > v.max_stamina * 0.25 {
        v.tired = false;
    }
    let dry = (THIRST.0 + if a.sprinting { THIRST.1 } else { 0.0 }) / 60.0 * a.dt + a.jumps as f32 * THIRST.2;
    v.thirst = (v.thirst - dry).max(0.0);
    if v.thirst <= 0.0 {
        clock.parched += a.dt;
        if clock.parched >= every {
            clock.parched = 0.0;
            out.push(Damage { amount: damage, cause: DamageCause::Starvation });
        }
    } else {
        clock.parched = 0.0;
    }
}

/// Один шаг правил: меняет голод, кислород и лечение в `v`, возвращает урон этого шага.
pub fn step(cfg: &SurvivalConfig, v: &mut Vitals, a: Activity, clock: &mut Clock) -> Vec<Damage> {
    let mut out = Vec::new();
    let per_min = cfg.hunger_base_per_min
        + if a.sprinting { cfg.hunger_sprint_per_min } else { 0.0 }
        + if a.swimming { cfg.hunger_swim_per_min } else { 0.0 };
    let spent = per_min / 60.0 * a.dt + a.jumps as f32 * cfg.hunger_per_jump + a.strikes as f32 * cfg.hunger_per_strike;
    v.hunger = (v.hunger - spent).clamp(0.0, v.max_hunger);

    if v.hunger <= 0.0 {
        clock.starve += a.dt;
        if clock.starve >= cfg.starve_every.max(0.1) {
            clock.starve = 0.0;
            out.push(Damage { amount: cfg.starve_damage, cause: DamageCause::Starvation });
        }
    } else {
        clock.starve = 0.0;
        if v.hunger >= v.max_hunger * cfg.regen_above && v.health > 0.0 {
            v.health = (v.health + cfg.regen_per_sec * a.dt).min(v.max_health);
        }
    }

    if a.heal > 0.0 && v.health > 0.0 {
        v.health = (v.health + a.heal * a.dt).min(v.max_health);
    }

    if a.hardcore {
        hardcore(v, &a, clock, cfg.starve_every.max(0.1), cfg.starve_damage, &mut out);
    }
    if let Some(speed) = a.landed
        && speed > cfg.fall_safe
    {
        out.push(Damage { amount: (speed - cfg.fall_safe) * cfg.fall_per_speed, cause: DamageCause::Fall });
    }

    if a.head_under && a.plume > 0.0 {
        v.oxygen = (v.oxygen + a.plume * a.dt).min(v.max_oxygen);
    } else if a.head_under {
        v.oxygen = (v.oxygen - cfg.oxygen_drain_per_sec * a.dt).max(0.0);
        if v.oxygen <= 0.0 {
            out.push(Damage::kill(DamageCause::Suffocation));
        }
    } else {
        v.oxygen = (v.oxygen + cfg.oxygen_refill_per_sec * a.dt).min(v.max_oxygen);
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn tick(
    time: Res<Time>,
    cfg: Res<SurvivalConfig>,
    dead: Res<crate::death_system::DeathState>,
    (water, plume): (Res<crate::water::Underwater>, Res<crate::underwater::vents::InPlume>),
    mut ex: ResMut<crate::player::Exertion>,
    mut strikes: MessageReader<crate::viewmodel::bridge::StrikeLanded>,
    mut v: ResMut<Vitals>,
    mut damage: MessageWriter<Damage>,
    mut clock: Local<Clock>,
    rules: Res<crate::rules::Rules>,
    me: Query<&Transform, With<crate::player::Player>>,
) {
    let strikes = strikes.read().count() as u32;
    let immune = ex.fall_immune > 0.0;
    ex.fall_immune = (ex.fall_immune - time.delta_secs()).max(0.0);
    let a = Activity {
        dt: time.delta_secs().min(0.1),
        sprinting: ex.sprinting,
        swimming: ex.swimming,
        jumps: std::mem::take(&mut ex.jumps),
        strikes,
        landed: landing(ex.landed.take(), immune),
        head_under: water.active(),
        plume: plume.0,
        heal: me.single().map_or(0.0, |t| crate::structures::king::heal(t.translation)),
        hardcore: rules.hardcore(),
    };
    if rules.creative() {
        return;
    }
    if !dead.alive() {
        return;
    }
    let mut next = *v;
    let mut cfg = cfg.clone();
    let k = rules.harm();
    cfg.hunger_base_per_min *= k;
    cfg.hunger_sprint_per_min *= k;
    cfg.hunger_swim_per_min *= k;
    for d in step(&cfg, &mut next, a, &mut clock) {
        damage.write(d);
    }
    // Не трогаем ресурс без изменений (HUD ждёт is_changed только при правке).
    if next != *v {
        *v = next;
    }
}

/// Приземление, которое ранит: во время неуязвимости после отброса — никакого.
pub fn landing(landed: Option<f32>, immune: bool) -> Option<f32> {
    landed.filter(|_| !immune)
}

/// Единственное место, где урон снимает здоровье.
fn apply_damage(
    mut damage: MessageReader<Damage>,
    dead: Res<crate::death_system::DeathState>,
    mut v: ResMut<Vitals>,
    mut last: ResMut<LastHit>,
    mut falls: MessageWriter<crate::death_system::FallImpact>,
    rules: Res<crate::rules::Rules>,
) {
    for d in damage.read() {
        // Пока идёт смерть и возрождение, игрок неуязвим.
        // Бесконечный урон — команда /kill: она берёт и в креативе.
        if (rules.creative() && d.amount.is_finite()) || !dead.alive() || v.health <= 0.0 || d.amount <= 0.0 {
            continue;
        }
        v.health = (v.health - d.amount * rules.harm()).max(0.0);
        last.0 = Some(d.cause);
        // Ранило, но не убило: камеру встряхивает удар о землю.
        if d.cause == DamageCause::Fall && v.health > 0.0 {
            falls.write(crate::death_system::FallImpact { damage: d.amount });
        }
    }
}

/// /kill — смерть (и в креативе). /hurt <n> [причина]: урон для проверки (причины: fall, starve, drown, cavein, hit).
fn commands_in(mut cmds: MessageReader<crate::chat::ChatCommand>, mut damage: MessageWriter<Damage>) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        let parts: Vec<&str> = c.split_whitespace().collect();
        if parts.first() == Some(&"kill") {
            damage.write(Damage { amount: f32::INFINITY, cause: DamageCause::Other });
        }
        if let ["hurt", n, rest @ ..] = parts.as_slice() {
            let cause = match rest.first().copied() {
                Some("fall") => DamageCause::Fall,
                Some("starve") => DamageCause::Starvation,
                Some("drown") => DamageCause::Suffocation,
                Some("cavein") => DamageCause::CaveIn,
                Some("hit") => DamageCause::OneShot,
                Some("kevin") => DamageCause::Kevin,
                Some("ram") => DamageCause::RamFish,
                Some("hamster") => DamageCause::Hamster,
                Some("bee") => DamageCause::Bee,
                _ => DamageCause::Other,
            };
            let amount = if *n == "kill" { f32::INFINITY } else { n.parse().unwrap_or(10.0) };
            damage.write(Damage { amount, cause });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> SurvivalConfig {
        SurvivalConfig::embedded()
    }

    fn act(dt: f32) -> Activity {
        Activity { dt, ..default() }
    }

    #[test]
    fn running_swimming_and_jumping_cost_more_hunger() {
        let c = cfg();
        let mut clock = Clock::default();
        let spend = |a: Activity| {
            let mut v = Vitals::default();
            step(&c, &mut v, a, &mut Clock::default());
            100.0 - v.hunger
        };
        let idle = spend(act(60.0));
        assert!(idle > 0.0);
        assert!(spend(Activity { sprinting: true, ..act(60.0) }) > idle * 2.0);
        assert!(spend(Activity { swimming: true, ..act(60.0) }) > idle * 2.0);
        assert!(spend(Activity { jumps: 10, ..act(60.0) }) > idle);
        assert!(spend(Activity { strikes: 10, ..act(60.0) }) > idle);
        let mut v = Vitals::default();
        assert!(step(&c, &mut v, act(1.0), &mut clock).is_empty());
    }

    #[test]
    fn health_regens_only_when_fed() {
        let c = cfg();
        let mut v = Vitals { health: 50.0, hunger: 90.0, ..default() };
        step(&c, &mut v, act(10.0), &mut Clock::default());
        assert!(v.health > 50.0);
        let mut v = Vitals { health: 50.0, hunger: 60.0, ..default() };
        step(&c, &mut v, act(10.0), &mut Clock::default());
        assert_eq!(v.health, 50.0);
    }

    /// Святилище лечит и голодного, но не мёртвого и не выше полного.
    #[test]
    fn sanctuary_heals_the_hungry_but_not_the_dead() {
        let heal = |health: f32| {
            let mut v = Vitals { health, hunger: 40.0, ..default() };
            step(&cfg(), &mut v, Activity { heal: 1.2, ..act(1.0) }, &mut Clock::default());
            v.health
        };
        assert!((heal(50.0) - 51.2).abs() < 1e-3);
        assert_eq!(heal(0.0), 0.0);
        assert_eq!(heal(99.9), 100.0);
    }

    #[test]
    fn empty_hunger_hurts_on_interval() {
        let c = cfg();
        let mut v = Vitals { hunger: 0.0, ..default() };
        let mut clock = Clock::default();
        let mut hits = 0;
        for _ in 0..(c.starve_every * 10.0 * 2.0 + 5.0) as usize {
            hits += step(&c, &mut v, act(0.1), &mut clock).iter().filter(|d| d.cause == DamageCause::Starvation).count();
        }
        assert_eq!(hits, 2);
    }

    #[test]
    fn falls_hurt_above_safe_speed() {
        let c = cfg();
        let fall = |speed: f32| {
            let mut v = Vitals::default();
            step(&c, &mut v, Activity { landed: Some(speed), ..act(0.016) }, &mut Clock::default())
                .iter()
                .filter(|d| d.cause == DamageCause::Fall)
                .map(|d| d.amount)
                .sum::<f32>()
        };
        // Обычный прыжок (8 м/с) не ранит, 20 м (около 32 м/с при g = 26) — смерть.
        assert_eq!(fall(8.0), 0.0);
        assert!(fall(16.0) > 0.0);
        assert!(fall((2.0 * 26.0 * 20.0f32).sqrt()) >= 100.0);
    }

    #[test]
    fn oxygen_drains_under_water_and_kills_at_zero() {
        let c = cfg();
        let mut v = Vitals::default();
        let mut clock = Clock::default();
        let mut killed = false;
        let mut secs = 0.0;
        while !killed && secs < 120.0 {
            killed = step(&c, &mut v, Activity { head_under: true, ..act(0.1) }, &mut clock)
                .iter()
                .any(|d| d.cause == DamageCause::Suffocation && d.amount.is_infinite());
            secs += 0.1;
        }
        assert!(killed && (30.0..60.0).contains(&secs), "{secs}");
        step(&c, &mut v, act(1.0), &mut clock);
        assert!(v.oxygen > 20.0);
        // В пузырях источника под водой — растёт, а не тратится.
        v.oxygen = 10.0;
        let plume = crate::underwater::vents::refill_rate(c.oxygen_drain_per_sec, v.max_oxygen);
        let dmg = step(&c, &mut v, Activity { head_under: true, plume, ..act(1.0) }, &mut clock);
        assert!(dmg.is_empty() && (v.oxygen - 22.5).abs() < 1e-3);
    }
}
