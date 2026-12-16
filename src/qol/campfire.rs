//! Костёр: дрова, огонь, жарка на решётке, окно, сохранение (docs/archive/QOL.md, раздел 3).
//!
//! Время костра — игровое: те же секунды, что у неба (`DayCycle::dt`). Вся логика — `Fire::step`,
//! она одинаково считает и кадр, и долгое отсутствие. Вид (пламя, искры, дым, «!») — функции времени
//! на заранее созданных детях, ничего не появляется и не исчезает в игре.
//! Окно — часть инвентаря (клетки `FIRE..`), пока оно открыто, вещи на решётке лежат в `ChestView::fire`.

use super::light_sources::{LightProfile, LightSource};
use crate::craft::Placed;
use crate::hands::voxel::Vox;
use crate::inventory::skin::Skin;
use crate::inventory::ui::SideButton;
use crate::inventory::{ChestView, FIRE_SLOTS, Inventory, InventoryUi, Item, Notice, Stack};
use crate::player::PlayerCamera;
use crate::sky::{CYCLE_SECS, DayCycle};
use crate::ui_skin::UiSound;
use bevy::camera::primitives::MeshAabb;
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

/// Полный костёр горит половину игровых суток (900 с), одно полено — четверть.
pub const CAMPFIRE_MAX_BURN: f32 = 0.5 * CYCLE_SECS;
pub const LOG_BURN: f32 = 0.25 * CYCLE_SECS;
/// Доля топлива, с которой костёр «слабый».
const LOW: f32 = 0.2;
/// Пламя и свет при нулевом топливе.
const MIN_FLAME: f32 = 0.35;
const COOK_SECS: f32 = 45.0;
const DIE_SECS: f32 = 1.5;
const SMOKE_SECS: f32 = 40.0;
const FLARE_SECS: f32 = 0.4;
const MARK_RANGE: f32 = 24.0;
const MARK_HZ: f32 = 1.5;

const PROFILE: LightProfile = LightProfile { color: Color::srgb(1.0, 0.62, 0.27), radius: 10.5, intensity: 105_000.0, flicker: 1.0 };

// ---------- правила ----------

pub struct CookRecipe {
    pub output: Item,
    pub secs: f32,
}

/// Что жарится по одному: то же, что в печи из одного продукта.
pub fn recipe(input: Item) -> Option<CookRecipe> {
    let output = match input {
        Item::Fish(s) => Item::Cooked(s),
        Item::Potato => Item::BakedPotato,
        Item::Acorn => Item::RoastedAcorn,
        _ => return None,
    };
    Some(CookRecipe { output, secs: COOK_SECS })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Burning,
    Low,
    Out,
}

/// Топливо (игровые секунды) и решётка.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fire {
    pub fuel: f32,
    pub slots: [Option<Stack>; FIRE_SLOTS],
    /// Сколько секунд уже жарится.
    pub cook: [f32; FIRE_SLOTS],
}

/// Влезет ли ещё полено.
pub fn accepts(fuel: f32) -> bool {
    fuel + LOG_BURN <= CAMPFIRE_MAX_BURN + 0.01
}

impl Fire {
    pub fn frac(&self) -> f32 {
        self.fuel / CAMPFIRE_MAX_BURN
    }

    pub fn state(&self) -> State {
        match self.frac() {
            f if f <= 0.0 => State::Out,
            f if f <= LOW => State::Low,
            _ => State::Burning,
        }
    }

    pub fn add_log(&mut self) -> bool {
        let ok = accepts(self.fuel);
        if ok {
            self.fuel = (self.fuel + LOG_BURN).min(CAMPFIRE_MAX_BURN);
        }
        ok
    }

    /// Прошло `dt` игровых секунд: жарится только то время, что горело. Возвращает, сколько дожарилось.
    pub fn step(&mut self, dt: f32) -> u32 {
        let lit = dt.clamp(0.0, self.fuel);
        self.fuel -= lit;
        let mut done = 0;
        for (s, t) in self.slots.iter_mut().zip(&mut self.cook) {
            let Some(r) = s.and_then(|s| recipe(s.item)) else {
                *t = 0.0;
                continue;
            };
            *t += lit;
            if *t >= r.secs {
                *t = 0.0;
                *s = Some(Stack::new(r.output, 1));
                done += 1;
            }
        }
        done
    }

    /// Вещи на решётке поменяли в окне: другой продукт жарится с начала.
    pub fn set_slots(&mut self, slots: &[Option<Stack>; FIRE_SLOTS]) {
        for (i, s) in slots.iter().enumerate() {
            if self.slots[i] != *s {
                self.slots[i] = *s;
                self.cook[i] = 0.0;
            }
        }
    }

    /// Доля готовности клетки; `None` — не жарится.
    fn progress(&self, i: usize) -> Option<f32> {
        let r = recipe(self.slots[i]?.item)?;
        Some((self.cook[i] / r.secs).clamp(0.0, 1.0))
    }

    /// Из сохранения: `end` — когда догорит, `saved` — когда сохранили, `now` — сейчас (одна шкала).
    pub fn restored(mut self, end: f32, saved: f32, now: f32) -> Self {
        self.fuel = (end - saved).clamp(0.0, CAMPFIRE_MAX_BURN);
        self.step((now - saved).max(0.0));
        self
    }
}

/// Размер пламени и света: 100 % до слабого огня, потом плавно к 35 %.
fn flame_scale(frac: f32) -> f32 {
    let t = (frac / LOW).clamp(0.0, 1.0);
    MIN_FLAME + (1.0 - MIN_FLAME) * t * t * (3.0 - 2.0 * t)
}

fn mark_visible(s: State, dist: f32) -> bool {
    s != State::Burning && dist <= MARK_RANGE
}

/// Клик по клетке решётки: по одной штуке, только то, что жарится.
pub fn slot_click(slot: &mut Option<Stack>, cursor: &mut Option<Stack>) -> Result<(), &'static str> {
    match (slot.as_mut(), cursor.as_mut()) {
        (_, None) => *cursor = slot.take(),
        (None, Some(c)) if recipe(c.item).is_some() => {
            *slot = Some(Stack { count: 1, ..*c });
            c.count -= 1;
            if c.count == 0 {
                *cursor = None;
            }
        }
        (Some(s), Some(c)) if s.same(c) && c.count < c.item.max_stack() => {
            c.count += 1;
            *slot = None;
        }
        (None, Some(_)) => return Err("Это на костре не жарят"),
        _ => {}
    }
    Ok(())
}

/// Shift+клик по своей клетке у открытого костра: еда — на решётку, древесина — в огонь.
pub fn quick_put(cell: &mut Option<Stack>, chest: &mut ChestView) {
    let Some(st) = cell.as_mut() else { return };
    if st.item.is_wood() {
        if !chest.add_log() {
            return;
        }
        st.count -= 1;
    } else if recipe(st.item).is_some() {
        for s in chest.fire.iter_mut().filter(|s| s.is_none()) {
            if st.count == 0 {
                break;
            }
            *s = Some(Stack { count: 1, ..*st });
            st.count -= 1;
        }
    }
    if st.count == 0 {
        *cell = None;
    }
}

impl ChestView {
    /// Полено в открытый костёр (дойдёт до него в `sync`). `false` — полный.
    pub fn add_log(&mut self) -> bool {
        let ok = accepts(self.fire_fuel);
        if ok {
            self.fire_fuel += LOG_BURN;
            self.fire_logs += 1;
        }
        ok
    }
}

// ---------- модель ----------

const CELL: f32 = 0.055;
/// Клетка знака «!».
const MARK_CELL: f32 = 0.032;
const FRAMES: usize = crate::camp::smooth::FIRE_FRAMES;
const FRAME_SECS: f32 = 0.07;
/// Высота решётки в клетках.
const GRILL: i32 = 4;
pub const HEIGHT: f32 = (GRILL + 1) as f32 * CELL;
const SPARKS: usize = 8;
const SMOKES: usize = 26;
/// Языков пламени: большой в середине и малые, которые то и дело вспыхивают в новом месте.
const TONGUES: usize = 8;
/// Прозрачность дыма по доле жизни клуба.
const SMOKE_FADE: [f32; 6] = [0.30, 0.60, 0.52, 0.38, 0.24, 0.10];
/// Места еды на решётке, м.
const FOOD: [(f32, f32); FIRE_SLOTS] = [(-0.23, -0.23), (0.23, -0.23), (-0.23, 0.23), (0.23, 0.23)];

/// Камни по кругу вплотную, зола, решётка прямо на камнях (как гладкий `smooth::campfire`).
pub fn vox(m: &mut Vox, shift: IVec3) {
    let iv = IVec3::new;
    for k in 0..10 {
        let a = k as f32 / 10.0 * std::f32::consts::TAU;
        let (x, z) = ((a.cos() * 8.0).round() as i32, (a.sin() * 8.0).round() as i32);
        let g = 0.40 + 0.05 * (k * 5 % 4) as f32;
        m.block(iv(x - 2, 0, z - 2) + shift, iv(x + 2, GRILL - 1, z + 2) + shift, |p| {
            let c = if (p.x + p.y * 2 + p.z) % 5 == 0 { g * 0.75 } else { g };
            [c, c, c * 1.04]
        });
    }
    // Зола.
    m.block(iv(-5, 0, -5) + shift, iv(5, 0, 5) + shift, |p| if (p.x * 3 + p.z * 5) % 4 == 0 { [0.22, 0.20, 0.19] } else { [0.12, 0.11, 0.11] });
    let iron = |_| [0.27, 0.27, 0.30];
    for k in [-6, -4, -2, 0, 2, 4, 6] {
        m.block(iv(k, GRILL, -7) + shift, iv(k, GRILL, 7) + shift, iron);
    }
    for z in [-7, 7] {
        m.block(iv(-6, GRILL, z) + shift, iv(6, GRILL, z) + shift, iron);
    }
}

/// Костёр в мире — гладкий (этап B правок 2026-12-10); в руке и на значке — кубики (`vox`).
pub fn mesh() -> Mesh {
    crate::camp::smooth::campfire(CELL, GRILL)
}

/// «!» с тёмной обводкой.
fn mark() -> Vox {
    let mut m = Vox::default();
    let mut cells = Vec::new();
    for (a, b) in [(0, 1), (5, 9)] {
        for y in a..=b {
            cells.extend([IVec3::new(0, y, 0), IVec3::new(1, y, 0)]);
        }
    }
    for p in &cells {
        for x in -1..=1 {
            for y in -1..=1 {
                m.set(*p + IVec3::new(x, y, 0), [0.10, 0.05, 0.03]);
            }
        }
    }
    for p in &cells {
        let c = if p.y >= 7 { [1.0, 0.80, 0.22] } else { [1.0, 0.60, 0.12] };
        m.set(*p, c);
        m.set(*p + IVec3::Z, c);
    }
    m
}

/// Клуб дыма: неровный кружок лицом в +Z, к краю тает. Шарик давал резкий край, и дым выглядел дисками.
fn puff() -> Mesh {
    use bevy::mesh::{Indices, PrimitiveTopology};
    const N: u32 = 18;
    let (mut pos, mut col, mut idx) = (vec![[0.0f32; 3]], vec![[1.0f32, 1.0, 1.0, 1.0]], Vec::new());
    for (k, (r, a)) in [(0.45, 0.75), (1.0, 0.0f32)].into_iter().enumerate() {
        for i in 0..N {
            let t = i as f32 / N as f32 * std::f32::consts::TAU;
            let r = 0.05 * r * (1.0 + 0.16 * (t * 3.0 + 1.0).sin() + 0.10 * (t * 5.0).cos());
            pos.push([t.cos() * r, t.sin() * r, 0.0]);
            col.push([1.0, 1.0, 1.0, a]);
            let (i0, i1) = (1 + i, 1 + (i + 1) % N);
            if k == 0 {
                idx.extend([0, i0, i1]);
            } else {
                idx.extend([i0, i0 + N, i1 + N, i0, i1 + N, i1]);
            }
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; pos.len()])
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(Indices::U32(idx))
}

#[derive(Resource)]
struct FireAssets {
    flame: [Handle<Mesh>; FRAMES],
    /// Кучи дров и угли на них (`smooth::campfire_logs`): у каждого костра своя, видна при топливе.
    logs: Vec<(Handle<Mesh>, Handle<Mesh>)>,
    wood: Handle<crate::structures::StructureMat>,
    mark: Handle<Mesh>,
    bit: Handle<Mesh>,
    glow: Handle<StandardMaterial>,
    flame_mat: Handle<StandardMaterial>,
    spark: Handle<StandardMaterial>,
    smoke: [Handle<StandardMaterial>; SMOKE_FADE.len()],
    puff: Handle<Mesh>,
    /// Освещённость, с которой покрашен дым.
    smoke_light: f32,
    steam: Handle<StandardMaterial>,
    /// Модель еды и как её положить на решётку.
    food: HashMap<Item, (Handle<Mesh>, Transform)>,
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>, mut smats: ResMut<Assets<crate::structures::StructureMat>>) {
    let logs = (0..crate::camp::smooth::LOG_PILES as u64)
        .map(|k| {
            let (l, e) = crate::camp::smooth::campfire_logs(CELL, k);
            (meshes.add(l), meshes.add(e))
        })
        .collect();
    let wood = crate::structures::new_material(&mut smats);
    // Blend — чтобы огонь и искры не писали глубину: иначе тени в углах (`near_pixels.wesl`) считали
    // их преградой, и вокруг костра плясало тёмное пятно.
    let mut unlit = |c: Color| materials.add(StandardMaterial { base_color: c, unlit: true, alpha_mode: AlphaMode::Blend, ..default() });
    let flame_mat = unlit(Color::WHITE);
    let (spark, steam) = (unlit(Color::srgb(1.0, 0.66, 0.22)), unlit(Color::srgb(0.88, 0.90, 0.92)));
    let smoke = SMOKE_FADE.map(|a| unlit(Color::srgba(0.5, 0.5, 0.5, a)));
    let glow = materials.add(StandardMaterial { base_color: Color::WHITE, unlit: true, ..default() });
    commands.insert_resource(FireAssets {
        flame: std::array::from_fn(|f| meshes.add(crate::camp::smooth::tongue(f))),
        logs,
        wood,
        mark: meshes.add(crate::craft::models::build(&mark(), MARK_CELL, 0.0)),
        // Искры, дым и пар — гладкие шарики, не кубики.
        bit: meshes.add(Sphere::new(0.024).mesh().ico(1).unwrap_or_else(|_| Cuboid::new(0.04, 0.04, 0.04).into())),
        puff: meshes.add(puff()),
        glow,
        flame_mat,
        spark,
        smoke,
        smoke_light: -1.0,
        steam,
        food: HashMap::default(),
    });
}

/// Плашмя, длиной 0,3 м, серединой в нуле по горизонтали и низом на решётке.
fn lay(mesh: &Mesh) -> Transform {
    let Some(b) = mesh.get_aabb() else {
        return Transform::default();
    };
    let (c, h) = (Vec3::from(b.center), Vec3::from(b.half_extents));
    // Самая тонкая сторона — вверх.
    let rot = if h.x <= h.y && h.x <= h.z {
        Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)
    } else if h.z <= h.y {
        Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)
    } else {
        Quat::IDENTITY
    };
    // Толстое (картошка) — поменьше, чтобы не торчало.
    let scale = (0.17 / h.max_element().max(0.01)).min(0.06 / h.min_element().max(0.001));
    let up = h.min_element() * scale;
    Transform { translation: rot * (-c * scale) + Vec3::Y * up, rotation: rot, scale: Vec3::splat(scale) }
}

// ---------- сущности ----------

#[derive(Component)]
pub struct Campfire {
    pub fire: Fire,
    /// Сколько секунд назад погас.
    out: f32,
    flare: f32,
    phase: f32,
}

#[derive(Component, Clone, Copy)]
enum Part {
    Flame(usize),
    Embers,
    Spark(usize),
    Smoke(usize),
    Steam(usize),
    Food(usize),
    Mark,
}

/// Дрова в костре: видны, пока есть топливо (и пока догорает).
#[derive(Component)]
struct Logs;

/// Костры из сохранения, которые ещё не появились.
#[derive(Resource, Default)]
pub struct SavedFires(pub Vec<(Vec3, Fire)>);

/// E по костру.
#[derive(Message)]
pub struct UseFire(pub Entity);

/// Новому костру — огонь, еда и свет.
fn furnish(
    mut commands: Commands,
    assets: Res<FireAssets>,
    mut saved: ResMut<SavedFires>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    q: Query<(Entity, &Placed, &Transform), Without<Campfire>>,
) {
    for (e, p, tf) in &q {
        if p.item != Item::Campfire {
            continue;
        }
        let at = saved.0.iter().position(|s| s.0.distance(tf.translation) < 0.02);
        let fire = at.map(|i| saved.0.swap_remove(i).1).unwrap_or_default();
        let phase = tf.translation.x * 3.1 + tf.translation.z;
        // Куча дров по месту костра: соседние костры выглядят по-разному.
        let pile = &assets.logs[(((tf.translation.x * 7.3 + tf.translation.z * 3.1).abs() * 10.0) as usize) % assets.logs.len()];
        // Для снимков: костры сразу горят.
        let fire = if crate::shot::active() && std::env::var_os("DREAMORE_FIRE").is_some() { Fire { fuel: CAMPFIRE_MAX_BURN, ..default() } } else { fire };
        // Камни, решётка и дрова стоят в самом огне: их тень от своего же света легла бы на землю
        // огромной дрожащей решёткой. Тень даёт только то, что вокруг костра.
        commands.entity(e).insert((Campfire { fire, out: 1e6, flare: 0.0, phase }, NotShadowCaster)).with_children(|c| {
            c.spawn((Logs, Mesh3d(pile.0.clone()), MeshMaterial3d(assets.wood.clone()), Transform::default(), Visibility::Hidden, NotShadowCaster));
            let mut add = |part: Part, mesh: &Handle<Mesh>, mat: &Handle<StandardMaterial>| {
                c.spawn((part, Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), Transform::default(), Visibility::Hidden, NotShadowCaster));
            };
            for i in 0..TONGUES {
                add(Part::Flame(i), &assets.flame[0], &assets.flame_mat);
            }
            add(Part::Embers, &pile.1, &assets.glow);
            add(Part::Mark, &assets.mark, &assets.glow);
            for i in 0..SPARKS {
                add(Part::Spark(i), &assets.bit, &assets.spark);
            }
            for i in 0..SMOKES {
                add(Part::Smoke(i), &assets.puff, &assets.smoke[0]);
            }
            for i in 0..FIRE_SLOTS {
                add(Part::Steam(i), &assets.bit, &assets.steam);
                let mat = materials.add(StandardMaterial { perceptual_roughness: 0.95, reflectance: 0.1, ..default() });
                add(Part::Food(i), &assets.bit, &mat);
            }
            let mut light = LightSource::new(PROFILE);
            light.power = 0.0;
            // Выше пламени: со светом на высоте столешницы тени вещей уходили за край света.
            c.spawn((light, Transform::from_xyz(0.0, 1.35, 0.0)));
        });
    }
}

/// Окно, дрова и время: здесь костёр меняется.
fn sync(
    time: Res<Time>,
    cycle: Res<DayCycle>,
    ui: Res<InventoryUi>,
    mut chest: ResMut<ChestView>,
    mut q: Query<(Entity, &mut Campfire)>,
    mut sounds: MessageWriter<UiSound>,
) {
    let dt = time.delta_secs();
    for (e, mut c) in &mut q {
        let open = chest.fire_open == Some(e);
        if open {
            c.fire.set_slots(&chest.fire);
            for _ in 0..std::mem::take(&mut chest.fire_logs) {
                log(&mut c, &mut sounds);
            }
        }
        for _ in 0..c.fire.step(cycle.dt) {
            sounds.write(UiSound("cooked"));
        }
        c.flare = (c.flare - dt).max(0.0);
        c.out = if c.fire.state() == State::Out { c.out + dt } else { 0.0 };
        if open {
            if chest.fire != c.fire.slots {
                chest.fire = c.fire.slots;
            }
            chest.fire_fuel = c.fire.fuel;
        }
    }
    let lost = chest.fire_open.is_some_and(|e| !q.contains(e));
    if chest.fire_open.is_some() && (!ui.open || lost) {
        chest.fire_open = None;
        chest.fire = default();
    }
}

fn log(c: &mut Campfire, sounds: &mut MessageWriter<UiSound>) -> bool {
    let was_out = c.fire.state() == State::Out;
    let ok = c.fire.add_log();
    if ok {
        if was_out {
            c.flare = FLARE_SECS;
        }
        sounds.write(UiSound("log"));
    }
    ok
}

/// E: с древесиной в руке — подкинуть, иначе открыть окно.
fn use_fire(
    mut msgs: MessageReader<UseFire>,
    mut q: Query<&mut Campfire>,
    mut inv: ResMut<Inventory>,
    mut ui: ResMut<InventoryUi>,
    mut chest: ResMut<ChestView>,
    mut notice: ResMut<Notice>,
    mut sounds: MessageWriter<UiSound>,
) {
    for UseFire(e) in msgs.read() {
        let Ok(mut c) = q.get_mut(*e) else { continue };
        if inv.held().is_some_and(Item::is_wood) {
            if log(&mut c, &mut sounds) {
                let slot = inv.selected;
                inv.use_one(slot);
            } else {
                notice.0 = Some(FULL.into());
            }
            continue;
        }
        chest.fire_open = Some(*e);
        chest.fire = c.fire.slots;
        chest.fire_fuel = c.fire.fuel;
        chest.fire_logs = 0;
        crate::inventory::set_open(&mut ui, &mut inv, true);
    }
}

const FULL: &str = "Дров пока хватает";

/// Подсказка под прицелом.
pub fn prompt(c: &Campfire, held: Option<Item>) -> String {
    if held.is_some_and(Item::is_wood) {
        return "[E] Подкинуть дров".into();
    }
    match c.fire.state() {
        State::Out => "[E] Костёр не горит".into(),
        _ => format!("[E] Костёр: {}", clock(c.fire.fuel)),
    }
}

fn clock(secs: f32) -> String {
    let s = secs.ceil() as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Тень от камней и решётки: есть, только пока костёр не горит. У горящего его же свет положил бы
/// на землю огромную дрожащую решётку.
fn shadow(mut commands: Commands, q: Query<(Entity, &Campfire, Has<NotShadowCaster>)>) {
    for (e, c, hidden) in &q {
        let burning = c.fire.state() != State::Out || c.out < DIE_SECS;
        if burning && !hidden {
            commands.entity(e).insert(NotShadowCaster);
        } else if !burning && hidden {
            commands.entity(e).remove::<NotShadowCaster>();
        }
    }
}

/// Пламя, искры, дым, пар, еда и «!».
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn draw(
    time: Res<Time>,
    mut assets: ResMut<FireAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    fires: Query<(&Campfire, &Transform, &Children), Without<Part>>,
    mut parts: Query<(&Part, &mut Transform, &mut Visibility, &mut Mesh3d, &mut MeshMaterial3d<StandardMaterial>)>,
    mut lights: Query<&mut LightSource>,
    sky: Res<crate::sky::SkyState>,
    mut logs: Query<&mut Visibility, (With<Logs>, Without<Part>)>,
) {
    let Ok(cam) = cam.single() else { return };
    let t = time.elapsed_secs();
    // Дым без освещения: ночью он должен темнеть вместе с миром.
    let light = 0.25 + 0.75 * sky.day;
    if !fires.is_empty() && (assets.smoke_light - light).abs() > 0.02 {
        assets.smoke_light = light;
        for (h, a) in assets.smoke.iter().zip(SMOKE_FADE) {
            if let Some(mut m) = materials.get_mut(h) {
                m.base_color = Color::srgba(0.56 * light, 0.55 * light, 0.56 * light, a);
            }
        }
    }
    for (c, tf, kids) in &fires {
        let state = c.fire.state();
        let lit = state != State::Out;
        let dying = if lit { 1.0 } else { (1.0 - c.out / DIE_SECS).max(0.0) };
        let k = flame_scale(c.fire.frac()) * dying;
        let flare = 1.0 + 0.6 * (c.flare / FLARE_SECS * std::f32::consts::PI).sin().max(0.0);
        // Частица `i`: доля жизни 0..1 и случайный угол на этот круг.
        let life = |i: usize, secs: f32| {
            let x = t / secs + i as f32 * 0.618 + c.phase;
            let h = ((x.floor() * 12.9898 + i as f32 * 78.233).sin() * 43_758.547).rem_euclid(1.0);
            (x.rem_euclid(1.0), h * std::f32::consts::TAU)
        };
        for kid in kids.iter() {
            if let Ok(mut v) = logs.get_mut(kid) {
                // Пустой костёр — без дров: только камни, зола и решётка.
                v.set_if_neq(if lit || c.out < DIE_SECS { Visibility::Inherited } else { Visibility::Hidden });
                continue;
            }
            if let Ok(mut l) = lights.get_mut(kid) {
                let power = k * flare;
                if l.power != power {
                    l.power = power;
                }
                continue;
            }
            let Ok((part, mut ptf, mut vis, mut mesh, mut mat)) = parts.get_mut(kid) else { continue };
            let on = match *part {
                Part::Flame(i) => {
                    // У каждого языка своя скорость кадров, иначе они колышутся строем.
                    let speed = 0.85 + 0.09 * i as f32;
                    let frame = ((t / FRAME_SECS * speed + c.phase + i as f32 * 5.3) as i64).rem_euclid(FRAMES as i64) as usize;
                    if mesh.0 != assets.flame[frame] {
                        mesh.0 = assets.flame[frame].clone();
                    }
                    let (at, w, h, yaw, on) = if i == 0 {
                        // Большой: дышит по высоте, иногда почти опадает, и медленно поворачивается.
                        let u = t + c.phase * 5.0;
                        let h = 11.0 + 1.9 * (u * 1.3).sin() + 1.6 * (u * 2.9 + 1.0).sin() + 1.1 * (u * 5.3 + 2.0).sin();
                        (Vec3::new((u * 0.9).sin() * 0.5, 0.0, (u * 0.7).cos() * 0.5), 2.6 - 0.07 * (h - 11.0), h, u * 0.5, true)
                    } else {
                        // Малые: вспыхнул, вырос, опал — и снова уже в другом месте.
                        let (p, a) = life(i, 0.9 + 0.23 * i as f32);
                        let r = (a * 7.7).fract();
                        let grow = (p * std::f32::consts::PI).sin().max(0.0).powf(0.6);
                        let out = 1.2 + 2.6 * (a * 3.3).fract();
                        (Vec3::new(a.cos() * out, 0.0, a.sin() * out), (1.0 + 0.9 * r) * (0.45 + 0.55 * grow), (4.0 + 6.0 * r) * grow, a, grow > 0.08)
                    };
                    ptf.translation = (at + Vec3::Y * 1.6) * CELL;
                    ptf.rotation = Quat::from_rotation_y(yaw);
                    let wide = w * CELL * (0.5 + 0.5 * k);
                    let side = wide / crate::camp::smooth::TONGUE_W;
                    ptf.scale = Vec3::new(side, (h * CELL * k).max(0.002), side) * flare;
                    k > 0.02 && on
                }
                Part::Embers => lit || c.out < DIE_SECS,
                Part::Spark(i) => {
                    let (p, a) = life(i, 1.3);
                    let r = 0.12 + 0.25 * p;
                    ptf.translation = Vec3::new(a.cos() * r, 0.3 + 1.5 * p * k.max(0.4), a.sin() * r);
                    ptf.scale = Vec3::splat((1.0 - p) * 0.9 + 0.1);
                    // Слабый огонь — меньше искр.
                    lit && (i as f32) < SPARKS as f32 * ((k - 0.2) / 0.8)
                }
                Part::Smoke(i) => {
                    // Клуб поднимается над огнём, растёт, уходит по ветру и тает.
                    let (p, a) = life(i, 5.0);
                    let from = if lit { 0.30 + 0.45 * k } else { 0.2 };
                    let sway = 0.07 * (p * 9.0 + a).sin();
                    ptf.translation = Vec3::new(a.cos() * (0.05 + 0.16 * p) + 0.55 * p * p + sway, from + 2.5 * p, a.sin() * (0.05 + 0.16 * p) + 0.2 * p * p);
                    ptf.scale = Vec3::new(1.0, 0.85, 1.0) * (1.4 + 3.6 * p.sqrt() + 1.6 * (a * 5.1).fract());
                    // Лицом к камере, у каждого клуба свой поворот.
                    ptf.rotation = tf.rotation.inverse() * cam.rotation() * Quat::from_rotation_z(a);
                    let m = &assets.smoke[((p * SMOKE_FADE.len() as f32) as usize).min(SMOKE_FADE.len() - 1)];
                    if mat.0 != *m {
                        mat.0 = m.clone();
                    }
                    // Догорел — дымит реже и недолго.
                    lit || (i % 2 == 0 && c.out < SMOKE_SECS)
                }
                Part::Steam(i) => {
                    let (p, a) = life(i, 1.6);
                    let (x, z) = FOOD[i];
                    ptf.translation = Vec3::new(x + a.cos() * 0.04, HEIGHT + 0.08 + 0.35 * p, z + a.sin() * 0.04);
                    ptf.scale = Vec3::splat(0.7 * (p * std::f32::consts::PI).sin().max(0.05));
                    lit && c.fire.progress(i).is_some_and(|f| f > 0.15)
                }
                Part::Food(i) => {
                    let Some(s) = c.fire.slots[i] else {
                        vis.set_if_neq(Visibility::Hidden);
                        continue;
                    };
                    if !assets.food.contains_key(&s.item) {
                        let m = crate::hands::models::item(s.item);
                        let l = lay(&m);
                        assets.food.insert(s.item, (meshes.add(m), l));
                    }
                    let (m, l) = &assets.food[&s.item];
                    if mesh.0 != *m {
                        mesh.0 = m.clone();
                    }
                    let (x, z) = FOOD[i];
                    let mut want = *l;
                    want.translation += Vec3::new(x, HEIGHT, z);
                    ptf.set_if_neq(want);
                    // Румянится ступеньками; готовое — своя модель без окраски.
                    let f = (c.fire.progress(i).unwrap_or(0.0) * 8.0).floor() / 8.0;
                    let color = Color::srgb(1.0 - 0.28 * f, 1.0 - 0.50 * f, 1.0 - 0.65 * f);
                    if materials.get(&mat.0).is_some_and(|m| m.base_color != color)
                        && let Some(mut m) = materials.get_mut(&mat.0)
                    {
                        m.base_color = color;
                    }
                    true
                }
                Part::Mark => {
                    let d = cam.translation() - tf.translation;
                    let face = Quat::from_rotation_y(d.x.atan2(d.z));
                    let bob = if (t * MARK_HZ * std::f32::consts::TAU).sin() > 0.0 { MARK_CELL } else { 0.0 };
                    let rot = tf.rotation.inverse() * face;
                    // Середина знака — над серединой костра.
                    ptf.translation = Vec3::Y * (1.05 + bob) + rot * Vec3::X * -MARK_CELL;
                    ptf.rotation = rot;
                    mark_visible(state, d.length())
                }
            };
            vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
        }
    }
}

// ---------- окно ----------

/// Часть окна с решёткой: видна, пока костёр открыт.
#[derive(Component)]
pub(crate) struct FirePart;

/// Полоска готовности под клеткой.
#[derive(Component)]
pub(crate) struct CookBar(usize);

/// Шкала дров: клик по ней подкидывает полено.
#[derive(Component)]
pub(crate) struct FuelBar;

#[derive(Component)]
pub(crate) struct FuelFill;

#[derive(Component)]
pub(crate) struct FireHint;

const BAR_BG: Color = Color::srgb(0.06, 0.065, 0.08);
const BAR_EDGE: Color = Color::srgb(0.36, 0.38, 0.42);

pub(crate) fn spawn_cook_bar(p: &mut ChildSpawnerCommands, i: usize) {
    p.spawn((
        Node { width: Val::Px(48.0), height: Val::Px(6.0), margin: UiRect::top(Val::Px(4.0)), ..default() },
        BackgroundColor(BAR_BG),
        Outline::new(Val::Px(1.0), Val::Px(0.0), BAR_EDGE),
    ))
    .with_children(|b| {
        b.spawn((CookBar(i), Node { width: Val::Px(0.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(Color::srgb(0.96, 0.72, 0.25))));
    });
}

pub(crate) fn spawn_fuel(p: &mut ChildSpawnerCommands, skin: &Skin, fonts: &crate::style::Fonts) {
    p.spawn((
        FuelBar,
        SideButton,
        RelativeCursorPosition::default(),
        Node { width: Val::Px(300.0), height: Val::Px(20.0), margin: UiRect::top(Val::Px(10.0)), border: UiRect::all(Val::Px(2.0)), ..default() },
        BackgroundColor(BAR_BG),
        BorderColor::all(BAR_EDGE),
    ))
    .with_children(|b| {
        b.spawn((FuelFill, Node { width: Val::Px(0.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(Color::srgb(1.0, 0.55, 0.15))));
    });
    p.spawn(Node { padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)), margin: UiRect::top(Val::Px(8.0)), min_height: Val::Px(26.0), ..default() }).with_children(|b| {
        b.spawn(crate::inventory::ui::plate_img(skin.button.clone()));
        b.spawn((FireHint, Text::new(""), fonts.text(16.0), TextColor(Color::WHITE)));
    });
}

/// Клик по шкале: полено с курсора или из инвентаря.
fn clicks(
    mouse: Res<ButtonInput<MouseButton>>,
    bar: Query<&RelativeCursorPosition, With<FuelBar>>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<Inventory>,
    mut chest: ResMut<ChestView>,
    mut notice: ResMut<Notice>,
) {
    if !ui.open || chest.fire_open.is_none() || !mouse.just_pressed(MouseButton::Left) || !bar.iter().any(|c| c.cursor_over()) {
        return;
    }
    let wood = |s: &Option<Stack>| s.is_some_and(|s| s.item.is_wood());
    let cell = if ui.cursor.is_some() { Some(&mut ui.cursor) } else { inv.slots.iter_mut().rev().find(|s| wood(s)) };
    let Some(cell) = cell.filter(|c| wood(c)) else {
        notice.0 = Some("Нужна древесина".into());
        return;
    };
    if chest.add_log() {
        crate::drops::take(cell, false);
    } else {
        notice.0 = Some(FULL.into());
    }
}

#[allow(clippy::type_complexity)]
fn show(
    ui: Res<InventoryUi>,
    chest: Res<ChestView>,
    fires: Query<&Campfire>,
    mut nodes: Query<&mut Node, (With<FirePart>, Without<CookBar>, Without<FuelFill>)>,
    mut bars: Query<(&CookBar, &mut Node), Without<FuelFill>>,
    mut fill: Query<&mut Node, (With<FuelFill>, Without<CookBar>)>,
    mut hint: Query<&mut Text, With<FireHint>>,
) {
    if ui.closing() {
        return;
    }
    let fire = chest.fire_open.and_then(|e| fires.get(e).ok()).map(|c| &c.fire);
    for mut n in &mut nodes {
        let want = if fire.is_some() { Display::Flex } else { Display::None };
        if n.display != want {
            n.display = want;
        }
    }
    let Some(fire) = fire else { return };
    let set = |n: &mut Mut<Node>, k: f32| {
        let w = Val::Percent((k * 50.0).ceil() * 2.0);
        if n.width != w {
            n.width = w;
        }
    };
    for (b, mut n) in &mut bars {
        set(&mut n, fire.progress(b.0).unwrap_or(0.0));
    }
    for mut n in &mut fill {
        set(&mut n, fire.frac());
    }
    let log = clock(LOG_BURN);
    let text = match fire.state() {
        State::Out => format!("Не горит. Клик по шкале — полено (+{log})"),
        _ if accepts(fire.fuel) => format!("Горит ещё {}. Клик по шкале — полено (+{log})", clock(fire.fuel)),
        _ => format!("Горит ещё {}. {FULL}", clock(fire.fuel)),
    };
    for mut t in &mut hint {
        if t.0 != text {
            t.0.clone_from(&text);
        }
    }
}

/// Отладка: Numpad 8 или /fire — костёр и всё к нему; Numpad 9 или /fire low — топливо 15 % у всех;
/// /fire full — полные с едой; /fire out — погасить; /fire open — открыть окно (снимки).
#[cfg(debug_assertions)]
fn debug_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut inv: ResMut<Inventory>,
    mut q: Query<(Entity, &mut Campfire)>,
    mut open: MessageWriter<UseFire>,
) {
    use crate::fishing::species::Species;
    let mut args: Vec<String> = cmds.read().filter_map(|c| c.0.trim().strip_prefix("fire").map(|a| a.trim().to_string())).collect();
    if keys.just_pressed(KeyCode::Numpad8) {
        args.push(String::new());
    }
    if keys.just_pressed(KeyCode::Numpad9) {
        args.push("low".into());
    }
    for a in args {
        if a.is_empty() {
            inv.add(Item::Campfire, 1);
            inv.add(Item::Wood, 8);
            inv.add(Item::Fish(Species::Sardine), 4);
        }
        for (e, mut c) in &mut q {
            match a.as_str() {
                "low" => c.fire.fuel = CAMPFIRE_MAX_BURN * 0.15,
                "out" => c.fire.fuel = 0.0,
                "full" => {
                    c.fire.fuel = CAMPFIRE_MAX_BURN;
                    c.fire.slots = [Item::Fish(Species::Sardine), Item::Fish(Species::Tuna), Item::Potato, Item::Cooked(Species::Tuna)].map(|i| Some(Stack::new(i, 1)));
                    c.fire.cook = [5.0, 35.0, 20.0, 0.0];
                }
                "open" => {
                    open.write(UseFire(e));
                }
                _ => {}
            }
        }
    }
}

pub struct CampfirePlugin;

impl Plugin for CampfirePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SavedFires>().add_message::<UseFire>().add_systems(Startup, setup).add_systems(
            Update,
            (furnish, use_fire, clicks.after(crate::inventory::ui::panel_clicks), sync, shadow, show, draw).chain().after(crate::inventory::toggle),
        );
        #[cfg(debug_assertions)]
        app.add_systems(Update, debug_keys.before(use_fire));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fishing::species::Species;

    fn fish() -> Option<Stack> {
        Some(Stack::new(Item::Fish(Species::Tuna), 1))
    }

    #[test]
    fn two_logs_fill_and_third_is_refused() {
        let mut f = Fire::default();
        assert!(f.add_log() && f.add_log());
        assert_eq!(f.fuel, CAMPFIRE_MAX_BURN);
        assert!(!f.add_log());
        assert_eq!(f.fuel, CAMPFIRE_MAX_BURN);
        f.step(LOG_BURN);
        assert!(f.add_log());
    }

    #[test]
    fn states_and_mark() {
        let at = |k: f32| Fire { fuel: CAMPFIRE_MAX_BURN * k, ..default() }.state();
        assert_eq!((at(1.0), at(0.21), at(0.19), at(0.001), at(0.0)), (State::Burning, State::Burning, State::Low, State::Low, State::Out));
        assert!(!mark_visible(State::Burning, 2.0));
        assert!(mark_visible(State::Low, 2.0) && mark_visible(State::Out, 24.0));
        assert!(!mark_visible(State::Out, 24.5));
    }

    #[test]
    fn flame_subsides_smoothly() {
        assert!((flame_scale(0.2) - 1.0).abs() < 1e-4 && (flame_scale(0.9) - 1.0).abs() < 1e-4);
        assert!((flame_scale(0.0) - 0.35).abs() < 1e-4);
        let v: Vec<f32> = (0..=100).map(|i| flame_scale(i as f32 * 0.002)).collect();
        assert!(v.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < 0.02));
    }

    #[test]
    fn cooks_only_while_lit() {
        let mut f = Fire::default();
        f.slots[0] = fish();
        assert_eq!(f.step(500.0), 0);
        assert_eq!((f.cook[0], f.fuel), (0.0, 0.0), "без огня ничего не идёт");
        f.fuel = 20.0;
        assert_eq!(f.step(500.0), 0);
        assert_eq!((f.cook[0], f.fuel), (20.0, 0.0), "только время горения");
        f.add_log();
        assert_eq!(f.step(25.0), 1);
        // Готовое лежит, пока не заберут.
        f.step(400.0);
        assert_eq!(f.slots[0].unwrap().item, Item::Cooked(Species::Tuna));
    }

    #[test]
    fn swapping_food_restarts_it() {
        let mut f = Fire { fuel: 100.0, ..default() };
        f.slots[1] = fish();
        f.step(10.0);
        let same = f.slots;
        f.set_slots(&same);
        assert_eq!(f.cook[1], 10.0);
        f.set_slots(&[None, Some(Stack::new(Item::Potato, 1)), None, None]);
        assert_eq!(f.cook[1], 0.0);
    }

    #[test]
    fn time_away_burns_only_to_the_end() {
        let saved = Fire { slots: [fish(), None, None, None], cook: [30.0, 0.0, 0.0, 0.0], ..default() };
        // Догорит в 1010, сейчас 5000: огонь горел 10 секунд.
        let f = saved.clone().restored(1010.0, 1000.0, 5000.0);
        assert_eq!((f.fuel, f.cook[0]), (0.0, 40.0));
        let f = saved.clone().restored(1010.0, 1000.0, 1000.0);
        assert_eq!((f.fuel, f.cook[0]), (10.0, 30.0));
        // За полночь: шкала не сбрасывается.
        let f = saved.restored(CYCLE_SECS + 100.0, CYCLE_SECS - 100.0, CYCLE_SECS - 100.0);
        assert_eq!(f.fuel, 200.0);
    }

    #[test]
    fn grill_takes_one_piece_and_only_food() {
        let (mut slot, mut cur) = (None, Some(Stack::new(Item::Fish(Species::Tuna), 3)));
        slot_click(&mut slot, &mut cur).unwrap();
        assert_eq!((slot.unwrap().count, cur.unwrap().count), (1, 2));
        slot_click(&mut slot, &mut cur).unwrap();
        assert_eq!((slot, cur.unwrap().count), (None, 3), "вернулось к курсору");
        let mut stone = Some(Stack::new(Item::Stone, 2));
        assert!(slot_click(&mut slot, &mut stone).is_err());
        assert_eq!((slot, stone.unwrap().count), (None, 2));
        let mut cooked = Some(Stack::new(Item::BakedPotato, 1));
        let mut none = None;
        slot_click(&mut cooked, &mut none).unwrap();
        assert_eq!((cooked, none.unwrap().item), (None, Item::BakedPotato));
    }

    #[test]
    fn shift_click_puts_food_and_logs() {
        let mut chest = ChestView::default();
        let mut cell = Some(Stack::new(Item::Potato, 6));
        quick_put(&mut cell, &mut chest);
        assert_eq!(cell.unwrap().count, 2);
        assert!(chest.fire.iter().all(Option::is_some));
        let mut wood = Some(Stack::new(Item::Wood, 3));
        (0..5).for_each(|_| quick_put(&mut wood, &mut chest));
        assert_eq!((wood.unwrap().count, chest.fire_logs), (1, 2), "лишнее полено не тратится");
    }
}
