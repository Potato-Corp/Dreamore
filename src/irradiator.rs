//! Облучатель: постройка-сервер 1990-х (бежевый корпус, наклонный монитор сверху), на передней
//! панели два настоящих отверстия. Левое (зелёная рамка) — приёмник: брошенный в него предмет
//! (Q или бросок из рук) засасывается в камеру, в камере два места, A и B. E открывает терминал:
//! содержимое камеры, «ЗАПУСК», «ВЕРНУТЬ» и журнал реакций с подсказками по рядам таблицы.
//! Через `RUN_SECS` готовый элемент вылетает из правого отверстия (жёлтая рамка) и открывает
//! свою клетку таблицы Ларбадора; неверное сочетание сжигает по штуке и даёт шлак.
//!
//! Реакции — данные `assets/config/reactions.ron`, проверка — чистая функция `react` с тестами.
//! Камера хранится в сохранении теми же строками `cslot`, что и сундук (`Chamber` вместо `ChestStore`).
//! Проверка: `/irradiator place [x z [градусы]]|open|run|throw <id*n>|fill <id*n> <id*n>`.

use crate::books::Books;
use crate::chat::ChatCommand;
use crate::drops::Dropped;
use crate::inventory::ui::PanelRoot;
use crate::inventory::{DropItem, Gain, InventoryUi, Item, ItemIcons, Notice, Stack};
use crate::item_physics::ItemBody;
use crate::larbador::{Larbador, element};
use crate::pda::Pda;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use serde::Deserialize;
use std::sync::OnceLock;

// ---------- реакции ----------

#[derive(Deserialize, Clone, Debug)]
pub struct Reaction {
    pub a: (String, u32),
    pub b: (String, u32),
    pub out: u8,
    pub hint: String,
    #[serde(default)]
    pub secret: bool,
}

impl Reaction {
    fn need(&self) -> [(Item, u32); 2] {
        [&self.a, &self.b].map(|(id, n)| (Item::from_id(id).unwrap_or(Item::Slag), *n))
    }
}

pub fn parse(src: &str) -> Result<Vec<Reaction>, String> {
    ron::from_str(src).map_err(|e| e.to_string())
}

pub fn reactions() -> &'static [Reaction] {
    static ALL: OnceLock<Vec<Reaction>> = OnceLock::new();
    ALL.get_or_init(|| {
        parse(include_str!("../assets/config/reactions.ron")).unwrap_or_else(|e| {
            error!("reactions.ron не читается: {e}");
            Vec::new()
        })
    })
}

/// Чем кончится запуск камеры.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Реакция: сколько взять из мест A и B, номер элемента.
    Element { take: [u32; 2], out: u8 },
    /// Неверное сочетание: по штуке из каждого непустого места, на выходе шлак.
    Slag,
    /// Камера пуста.
    Empty,
}

/// Чистая проверка камеры: порядок A и B не важен, лишнее остаётся в камере.
pub fn react(slots: &[Option<(Item, u32)>; 2]) -> Outcome {
    if slots.iter().all(Option::is_none) {
        return Outcome::Empty;
    }
    for r in reactions() {
        let [x, y] = r.need();
        for (i, j) in [(0, 1), (1, 0)] {
            if let (Some(a), Some(b)) = (slots[i], slots[j])
                && a.0 == x.0
                && b.0 == y.0
                && a.1 >= x.1
                && b.1 >= y.1
            {
                let mut take = [0; 2];
                take[i] = x.1;
                take[j] = y.1;
                return Outcome::Element { take, out: r.out };
            }
        }
    }
    Outcome::Slag
}

// ---------- постройка ----------

/// Сколько идёт реакция, с.
pub const RUN_SECS: f32 = 12.0;

use crate::cabinet::{HOLE_HALF, INTAKE_X, OUTLET_X, hole};

/// Камера Облучателя: места A и B и сколько осталось до конца реакции.
#[derive(Component, Default, Clone)]
pub struct Chamber {
    pub slots: [Option<Stack>; 2],
    /// Секунд до конца реакции (0 — стоит).
    pub run: f32,
    /// Чем кончилась последняя реакция (номер элемента, 0 — шлак) и сколько ещё вспышке гореть:
    /// для эффектов (`fx`), не сохраняется.
    pub last: Option<u8>,
    pub flash: f32,
}

impl Chamber {
    /// Из клеток сохранения (как у сундука).
    pub fn from_store(store: Option<[Option<Stack>; crate::inventory::CHEST_SLOTS]>) -> Self {
        let s = store.unwrap_or([None; crate::inventory::CHEST_SLOTS]);
        Self { slots: [s[0], s[1]], ..default() }
    }

    /// Положить стопку: в место с таким же предметом или в пустое. false — некуда.
    pub fn put(&mut self, st: Stack) -> bool {
        if self.run > 0.0 {
            return false;
        }
        if let Some(s) = self.slots.iter_mut().flatten().find(|s| s.same(&st)) {
            s.count += st.count;
            return true;
        }
        if let Some(s) = self.slots.iter_mut().find(|s| s.is_none()) {
            *s = Some(st);
            return true;
        }
        false
    }

    fn view(&self) -> [Option<(Item, u32)>; 2] {
        self.slots.map(|s| s.map(|s| (s.item, s.count)))
    }
}

/// Последний результат для терминала.
#[derive(Resource, Default)]
pub struct Terminal {
    pub line: String,
    /// Страница журнала: ряд таблицы 2..=4 (индекс 0..3).
    page: usize,
    /// Открыт выбор предмета для ячейки камеры (0 — A, 1 — B).
    pick: Option<usize>,
}

// ---------- плагин ----------

#[derive(Component)]
struct Glow;

#[derive(Component)]
#[require(crate::ui_flicker::Terminal)]
struct IrrRoot;
#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct IrrClose;
#[derive(Component, Clone, Copy, PartialEq)]
#[require(crate::cursor::Clickable)]
enum IrrButton {
    Run,
    Back,
    /// Открыть таблицу Ларбадора (её «Назад» вернёт в терминал).
    Table,
    Page(usize),
    /// Выбор предмета: вынуть содержимое ячейки / закрыть выбор.
    PickClear,
    PickCancel,
}
/// Ячейка окна камеры: 0 — A, 1 — B, 2 — результат.
#[derive(Component)]
struct CellBox(usize);
/// Нажатие по ячейке A или B открывает выбор предмета.
#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct CellButton(usize);
#[derive(Component)]
struct CellIcon(usize);
/// Знак в пустой ячейке: «+» у A и B, «?» у результата.
#[derive(Component)]
struct CellMark(usize);
#[derive(Component)]
struct CellCount(usize);
#[derive(Component)]
struct CellName(usize);
/// Окно выбора предмета поверх экрана.
#[derive(Component)]
struct Picker;
#[derive(Component)]
struct PickerTitle;
#[derive(Component)]
struct PickerGrid;
/// Плитка выбора: номер клетки инвентаря.
#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct PickItem(usize);
#[derive(Component)]
struct StatusText;
#[derive(Component)]
struct ResultText;
#[derive(Component)]
struct Journal;

/// Строка журнала с открытым рецептом (номер клетки): ПКМ — закрепить.
#[derive(Component)]
#[require(crate::cursor::Clickable)]
struct JournalEntry(u8);

pub struct IrradiatorPlugin;

impl Plugin for IrradiatorPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Terminal>().add_systems(
            Update,
            (
                commands_in,
                (attach, absorb, run, fx, motes).run_if(crate::menu::playing),
                spawn_ui,
                window_input,
                pin_journal,
                draw_window,
            )
                .chain(),
        );
    }
}

/// Новый Облучатель: свет у выдачи (мигает во время реакции).
fn attach(mut commands: Commands, added: Query<Entity, Added<Chamber>>) {
    for e in &added {
        commands.entity(e).with_children(|c| {
            c.spawn((
                Glow,
                PointLight { color: Color::srgb(0.3, 1.0, 0.5), intensity: 0.0, range: 4.0, ..default() },
                Transform::from_translation(hole(OUTLET_X) + Vec3::Z * 0.15),
            ));
        });
    }
}

/// Брошенный в приёмник предмет попадает в камеру; если места нет — отлетает обратно.
fn absorb(
    mut commands: Commands,
    mut items: Query<(Entity, &Dropped, &mut Transform, Option<&mut ItemBody>), Without<Chamber>>,
    mut irr: Query<(&GlobalTransform, &mut Chamber)>,
    mut notice: ResMut<Notice>,
) {
    for (gt, mut ch) in &mut irr {
        let inv = gt.affine().inverse();
        let mouth = hole(INTAKE_X);
        let half = Vec2::splat(HOLE_HALF + 0.08);
        for (e, d, mut tf, body) in &mut items {
            if body.as_ref().is_some_and(|b| b.held) {
                continue;
            }
            let p = inv.transform_point3(tf.translation);
            let inside = (p.x - mouth.x).abs() < half.x && (p.y - mouth.y).abs() < half.y + 0.1 && p.z > mouth.z - 0.35 && p.z < mouth.z + 0.45;
            if !inside {
                continue;
            }
            if ch.put(d.stack) {
                commands.entity(e).despawn();
                continue;
            }
            // Камера занята: выкинуть обратно вперёд.
            let fwd = gt.affine().transform_vector3(Vec3::Z).normalize_or_zero();
            tf.translation = gt.affine().transform_point3(mouth + Vec3::Z * 0.55);
            if let Some(mut b) = body {
                b.vel = fwd * 2.5 + Vec3::Y * 1.5;
                b.resting = false;
            }
            notice.0 = Some(if ch.run > 0.0 { "Облучатель работает: подожди конца реакции" } else { "В камере уже два вида: верни лишнее в терминале" }.into());
        }
    }
}

/// Реакция идёт: свет мигает; в конце — элемент или шлак из правого отверстия.
#[allow(clippy::too_many_arguments)]
fn run(
    time: Res<Time>,
    mut irr: Query<(&GlobalTransform, &mut Chamber, &Children)>,
    mut lights: Query<&mut PointLight, With<Glow>>,
    mut drops: MessageWriter<DropItem>,
    mut table: ResMut<Larbador>,
    mut pda: ResMut<Pda>,
    mut term: ResMut<Terminal>,
) {
    let dt = time.delta_secs();
    for (gt, mut ch, kids) in &mut irr {
        let on = ch.run > 0.0;
        // Свет цвета будущего результата; в конце — вспышка.
        let tint = match react(&ch.view()) {
            Outcome::Element { out, .. } => Some(out),
            _ => None,
        }
        .or(ch.last.filter(|n| *n > 0))
        .map_or(Color::srgb(1.0, 0.55, 0.2), |n| {
            let [r, g, b] = crate::larbador::color(n);
            Color::srgb(r, g, b)
        });
        ch.flash = (ch.flash - dt).max(0.0);
        for k in kids.iter() {
            if let Ok(mut l) = lights.get_mut(k) {
                let ramp = 1.0 - (ch.run / RUN_SECS).clamp(0.0, 1.0);
                let want = if on { 30_000.0 * (0.5 + 0.5 * ramp) * (0.6 + 0.4 * (time.elapsed_secs() * (10.0 + 20.0 * ramp)).sin()) } else { 0.0 } + ch.flash * 260_000.0;
                if l.intensity != want {
                    l.intensity = want;
                }
                if l.color != tint {
                    l.color = tint;
                }
            }
        }
        if !on {
            continue;
        }
        ch.run -= dt;
        if ch.run > 0.0 {
            continue;
        }
        ch.run = 0.0;
        let out = match react(&ch.view()) {
            Outcome::Element { take, out } => {
                for (s, n) in ch.slots.iter_mut().zip(take) {
                    take_from(s, n);
                }
                let fresh = table.open(out, &mut pda);
                ch.last = Some(out);
                ch.flash = 0.35;
                let e = element(out);
                term.line = match (e, fresh) {
                    (Some(e), true) => format!("УСПЕХ: {} {} · НОВАЯ КЛЕТКА {}", e.sym, e.name, e.n),
                    (Some(e), false) => format!("УСПЕХ: {} {}", e.sym, e.name),
                    _ => "УСПЕХ".into(),
                };
                Stack::new(Item::Element(out), 1)
            }
            _ => {
                for s in &mut ch.slots {
                    take_from(s, 1);
                }
                term.line = "РЕАКЦИИ НЕТ. НА ВЫХОДЕ ШЛАК".into();
                pda.slag += 1;
                ch.last = Some(0);
                ch.flash = 0.12;
                Stack::new(Item::Slag, 1)
            }
        };
        let a = gt.affine();
        let fwd = a.transform_vector3(Vec3::Z).normalize_or_zero();
        let at = a.transform_point3(hole(OUTLET_X) + Vec3::Z * 0.12);
        drops.write(DropItem { stack: out, at: Some((at, fwd * 2.2 + Vec3::Y * 1.8)), calm: false });
    }
}

/// Искорка эффекта: летит, тормозит, тает. `pull` — тянет к точке (втягивание в приёмник).
/// Общая и для торгового автомата (`shop::fx`).
#[derive(Component)]
pub(crate) struct Mote {
    pub vel: Vec3,
    pub age: f32,
    pub life: f32,
    pub size: f32,
    pub pull: Option<Vec3>,
    pub rise: f32,
}

/// Общие меш и материалы искорок.
#[derive(Default)]
pub(crate) struct MoteAssets {
    cube: Option<Handle<Mesh>>,
    mats: Vec<(u32, Handle<StandardMaterial>)>,
}

impl MoteAssets {
    /// Поставить искорку.
    pub fn spawn(&mut self, commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, at: Vec3, color: [f32; 3], mote: Mote) {
        let cube = self.cube.get_or_insert_with(|| meshes.add(Cuboid::new(1.0, 1.0, 1.0))).clone();
        let size = mote.size;
        commands.spawn((mote, Mesh3d(cube), MeshMaterial3d(self.mat(mats, color)), Transform::from_translation(at).with_scale(Vec3::splat(size)), bevy::light::NotShadowCaster));
    }

    pub fn mat(&mut self, mats: &mut Assets<StandardMaterial>, c: [f32; 3]) -> Handle<StandardMaterial> {
        let key = ((c[0] * 31.0) as u32) << 10 | ((c[1] * 31.0) as u32) << 5 | (c[2] * 31.0) as u32;
        if let Some((_, h)) = self.mats.iter().find(|(k, _)| *k == key) {
            return h.clone();
        }
        let h = mats.add(StandardMaterial { base_color: Color::srgb(c[0], c[1], c[2]), emissive: LinearRgba::rgb(c[0] * 3.0, c[1] * 3.0, c[2] * 3.0), unlit: true, ..default() });
        self.mats.push((key, h.clone()));
        h
    }
}

/// Эффекты реакции (просьба 2026-12-04): пока идёт — у приёмника искры втягиваются внутрь, над
/// выдачей поднимаются искры цвета будущего элемента, чем ближе конец, тем гуще; в конце — выброс
/// из выдачи (элемент — цветной фонтан и кольцо, шлак — серо-рыжий дым).
#[allow(clippy::too_many_arguments)]
fn fx(
    mut commands: Commands,
    time: Res<Time>,
    irr: Query<(Entity, &GlobalTransform, &Chamber)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut assets: Local<MoteAssets>,
    mut prev: Local<Vec<(Entity, f32)>>,
    mut acc: Local<f32>,
    mut seed: Local<u32>,
) {
    let cube = assets.cube.get_or_insert_with(|| meshes.add(Cuboid::new(1.0, 1.0, 1.0))).clone();
    let mut rnd = || {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 8) as f32 / (1u32 << 24) as f32
    };
    *acc += time.delta_secs();
    let tick = *acc >= 0.045;
    if tick {
        *acc = 0.0;
    }
    let mut now: Vec<(Entity, f32)> = Vec::new();
    for (e, gt, ch) in &irr {
        now.push((e, ch.run));
        let a = gt.affine();
        let fwd = a.transform_vector3(Vec3::Z).normalize_or_zero();
        let outlet = a.transform_point3(hole(OUTLET_X) + Vec3::Z * 0.05);
        let intake = a.transform_point3(hole(INTAKE_X) + Vec3::Z * 0.05);
        let color = |n: Option<u8>| match n {
            Some(n) if n > 0 => crate::larbador::color(n),
            _ => [1.0, 0.55, 0.2],
        };
        if ch.run > 0.0 && tick {
            let expect = match react(&ch.view()) {
                Outcome::Element { out, .. } => Some(out),
                _ => Some(0),
            };
            let c = color(expect);
            let ramp = 1.0 - (ch.run / RUN_SECS).clamp(0.0, 1.0);
            // Втягивание: искра появляется перед приёмником и летит в него.
            let from = intake + fwd * (0.45 + rnd() * 0.3) + Vec3::new(rnd() - 0.5, rnd() - 0.5, rnd() - 0.5) * 0.35;
            commands.spawn((
                Mote { vel: Vec3::ZERO, age: 0.0, life: 0.5, size: 0.025, pull: Some(intake), rise: 0.0 },
                Mesh3d(cube.clone()),
                MeshMaterial3d(assets.mat(&mut mats, [0.6, 1.0, 0.7])),
                Transform::from_translation(from).with_scale(Vec3::splat(0.025)),
                bevy::light::NotShadowCaster,
            ));
            // Над выдачей — искры цвета результата.
            for _ in 0..(1 + (ramp * 3.0) as usize) {
                let off = Vec3::new(rnd() - 0.5, 0.0, rnd() - 0.5) * 0.3;
                commands.spawn((
                    Mote { vel: fwd * 0.2 + off, age: 0.0, life: 0.7 + rnd() * 0.5, size: 0.02 + rnd() * 0.02, pull: None, rise: 0.9 },
                    Mesh3d(cube.clone()),
                    MeshMaterial3d(assets.mat(&mut mats, c)),
                    Transform::from_translation(outlet + off * 0.5 + fwd * 0.05).with_scale(Vec3::splat(0.03)),
                    bevy::light::NotShadowCaster,
                ));
            }
        }
        // Конец реакции: выброс.
        let was = prev.iter().find(|(p, _)| *p == e).map_or(0.0, |(_, r)| *r);
        if was > 0.0 && ch.run <= 0.0 {
            let slag = ch.last == Some(0);
            let c = color(ch.last);
            let n = if slag { 22 } else { 40 };
            for k in 0..n {
                let (col, size, speed, life, rise) = if slag {
                    let g = 0.25 + rnd() * 0.25;
                    (if k % 4 == 0 { [1.0, 0.5, 0.15] } else { [g, g, g] }, 0.05 + rnd() * 0.05, 0.8 + rnd(), 1.2 + rnd() * 0.6, 0.7)
                } else {
                    let w = rnd() * 0.5;
                    ([c[0] + (1.0 - c[0]) * w, c[1] + (1.0 - c[1]) * w, c[2] + (1.0 - c[2]) * w], 0.025 + rnd() * 0.03, 2.0 + rnd() * 2.0, 0.6 + rnd() * 0.5, 0.3)
                };
                let dir = (fwd + Vec3::new(rnd() - 0.5, rnd() * 0.9, rnd() - 0.5) * 1.3).normalize_or(fwd);
                commands.spawn((
                    Mote { vel: dir * speed, age: 0.0, life, size, pull: None, rise },
                    Mesh3d(cube.clone()),
                    MeshMaterial3d(assets.mat(&mut mats, col)),
                    Transform::from_translation(outlet + fwd * 0.08).with_scale(Vec3::splat(size)),
                    bevy::light::NotShadowCaster,
                ));
            }
            if !slag {
                // Кольцо вокруг выдачи.
                let right = fwd.cross(Vec3::Y).normalize_or(Vec3::X);
                for k in 0..18 {
                    let ang = k as f32 / 18.0 * std::f32::consts::TAU;
                    let dir = right * ang.cos() + Vec3::Y * ang.sin();
                    commands.spawn((
                        Mote { vel: dir * 2.2 + fwd * 0.4, age: 0.0, life: 0.45, size: 0.03, pull: None, rise: 0.0 },
                        Mesh3d(cube.clone()),
                        MeshMaterial3d(assets.mat(&mut mats, [1.0, 1.0, 1.0])),
                        Transform::from_translation(outlet + fwd * 0.1).with_scale(Vec3::splat(0.03)),
                        bevy::light::NotShadowCaster,
                    ));
                }
            }
        }
    }
    *prev = now;
}

fn motes(mut commands: Commands, time: Res<Time>, mut q: Query<(Entity, &mut Mote, &mut Transform)>) {
    let dt = time.delta_secs().min(0.05);
    for (e, mut m, mut tf) in &mut q {
        m.age += dt;
        if m.age >= m.life {
            commands.entity(e).despawn();
            continue;
        }
        if let Some(to) = m.pull {
            let d = to - tf.translation;
            m.vel = d.normalize_or_zero() * (1.0 + 6.0 * m.age / m.life);
            if d.length() < 0.04 {
                m.age = m.life;
            }
        } else {
            let k = (1.0 - 2.2 * dt).max(0.0);
            m.vel *= k;
            m.vel.y += m.rise * dt;
        }
        tf.translation += m.vel * dt;
        let t = m.age / m.life;
        tf.scale = Vec3::splat(m.size * (1.0 - t * t).max(0.05));
        tf.rotation *= Quat::from_rotation_y(dt * 6.0);
    }
}

fn take_from(s: &mut Option<Stack>, n: u32) {
    if let Some(st) = s {
        st.count = st.count.saturating_sub(n);
        if st.count == 0 {
            *s = None;
        }
    }
}

/// Запустить камеру, если в ней что-то есть.
fn start(ch: &mut Chamber, term: &mut Terminal) {
    if ch.run > 0.0 {
        return;
    }
    if react(&ch.view()) == Outcome::Empty {
        term.line = "КАМЕРА ПУСТА. НАЖМИ НА ЯЧЕЙКУ И ВЫБЕРИ ПРЕДМЕТ".into();
        return;
    }
    ch.run = RUN_SECS;
    term.line.clear();
}

#[allow(clippy::too_many_arguments)]
fn commands_in(
    mut cmds: MessageReader<ChatCommand>,
    mut books: ResMut<Books>,
    mut ui: ResMut<InventoryUi>,
    mut inv: ResMut<crate::inventory::Inventory>,
    mut irr: Query<(Entity, &GlobalTransform, &mut Chamber)>,
    player: Query<&Transform, With<crate::player::Player>>,
    mut term: ResMut<Terminal>,
    mut spawn: MessageWriter<crate::craft::SpawnPlaced>,
    mut drops: MessageWriter<DropItem>,
) {
    for ChatCommand(c) in cmds.read() {
        let Some(arg) = c.strip_prefix("irradiator") else {
            continue;
        };
        let me = player.single().map(|t| t.translation).unwrap_or_default();
        let nearest = irr.iter_mut().min_by(|a, b| a.1.translation().distance(me).total_cmp(&b.1.translation().distance(me)));
        let words: Vec<&str> = arg.split_whitespace().collect();
        match words.as_slice() {
            ["place", rest @ ..] => {
                let p = player.single().copied().unwrap_or_default();
                let mut f = p.forward().as_vec3();
                f.y = 0.0;
                let mut at = p.translation + f.normalize_or_zero() * 2.5;
                // `/irradiator place x z [градусы]` — в точку на поверхности (для снимков), перед по умолчанию в +Z.
                if let [x, z, deg @ ..] = rest
                    && let (Ok(x), Ok(z)) = (x.parse::<f32>(), z.parse::<f32>())
                {
                    at = Vec3::new(x, 100.0, z);
                    let a = deg.first().and_then(|d| d.parse::<f32>().ok()).unwrap_or(0.0).to_radians();
                    f = -Vec3::new(a.sin(), 0.0, a.cos());
                }
                let ground = crate::camp::mine::ground(at + Vec3::Y);
                // Перед смотрит на игрока.
                spawn.write(crate::craft::SpawnPlaced { item: Item::Irradiator, at: Vec3::new(at.x, ground - 0.06, at.z), yaw: (-f.x).atan2(-f.z), store: None });
            }
            ["fill", a, b] => {
                if let Some((_, _, mut ch)) = nearest {
                    let parse = |w: &str| {
                        let (id, n) = w.split_once('*').unwrap_or((w, "1"));
                        Item::from_id(id).map(|i| Stack::new(i, n.parse().unwrap_or(1)))
                    };
                    ch.slots = [parse(a), parse(b)];
                }
            }
            // Бросок в приёмник с полутора метров (проверка затягивания).
            ["throw", w] => {
                let (id, n) = w.split_once('*').unwrap_or((w, "1"));
                if let (Some((_, gt, _)), Some(item)) = (nearest, Item::from_id(id)) {
                    let a = gt.affine();
                    let from = a.transform_point3(hole(INTAKE_X) + Vec3::new(0.0, 0.4, 1.5));
                    let to = a.transform_point3(hole(INTAKE_X));
                    let vel = (to - from) * 2.5 + Vec3::Y * 1.2;
                    drops.write(DropItem { stack: Stack::new(item, n.parse().unwrap_or(1)), at: Some((from, vel)), calm: true });
                }
            }
            ["run"] => {
                if let Some((_, _, mut ch)) = nearest {
                    start(&mut ch, &mut term);
                }
            }
            _ => {
                if let Some((e, _, _)) = nearest {
                    books.page = None;
                    books.close_overlay();
                    books.irr = Some(e);
                    crate::inventory::set_open(&mut ui, &mut inv, true);
                }
            }
        }
    }
}

// ---------- терминал ----------

const GREEN: Color = Color::srgb(41.0 / 255.0, 204.0 / 255.0, 82.0 / 255.0);
const BRIGHT: Color = Color::srgb(0.2, 1.0, 0.4);
const DIM: Color = Color::srgb(0.10, 0.45, 0.20);
const BLACK: Color = Color::srgb(5.0 / 255.0, 8.0 / 255.0, 5.0 / 255.0);
const BEIGE: Color = Color::srgb_u8(0xd9, 0xcb, 0xa3);
const BEIGE_DARK: Color = Color::srgb_u8(0x8f, 0x7f, 0x5a);
const INK: Color = Color::srgb_u8(0x3b, 0x31, 0x22);

fn text(fonts: &crate::style::Fonts, s: &str, size: f32, color: Color) -> impl Bundle {
    (Text::new(s), fonts.text(size), TextColor(color))
}

fn button(p: &mut ChildSpawnerCommands, fonts: &crate::style::Fonts, b: IrrButton, label: &str) {
    p.spawn((
        b,
        RelativeCursorPosition::default(),
        Node { padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)), border: UiRect::all(Val::Px(1.0)), ..default() },
        BorderColor::all(GREEN),
        BackgroundColor(Color::NONE),
    ))
    .with_children(|c| {
        c.spawn(text(fonts, label, 15.0, GREEN));
    });
}

const CELL_PX: f32 = 80.0;

/// Ячейка окна камеры (0 — A, 1 — B) или результата (2) с подписью снизу.
fn cell(p: &mut ChildSpawnerCommands, fonts: &crate::style::Fonts, i: usize) {
    p.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(4.0), width: Val::Px(CELL_PX + 50.0), ..default() })
        .with_children(|c| {
            let mut b = c.spawn((
                CellBox(i),
                Node {
                    width: Val::Px(CELL_PX),
                    height: Val::Px(CELL_PX),
                    border: UiRect::all(Val::Px(2.0)),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                BorderColor::all(if i == 2 { BRIGHT } else { GREEN }),
                BackgroundColor(Color::NONE),
            ));
            if i < 2 {
                b.insert((CellButton(i), RelativeCursorPosition::default()));
            }
            b.with_children(|b| {
                b.spawn((CellIcon(i), Node { width: Val::Px(56.0), height: Val::Px(56.0), ..default() }, ImageNode::default(), Visibility::Hidden));
                b.spawn((CellMark(i), text(fonts, "", 36.0, DIM), Node { position_type: PositionType::Absolute, ..default() }));
                b.spawn((
                    CellCount(i),
                    text(fonts, "", 15.0, BRIGHT),
                    Node { position_type: PositionType::Absolute, right: Val::Px(4.0), bottom: Val::Px(2.0), ..default() },
                ));
            });
            c.spawn((CellName(i), text(fonts, "", 13.0, GREEN), TextLayout::justify(Justify::Center)));
        });
}

fn spawn_ui(mut commands: Commands, root: Query<Entity, With<PanelRoot>>, done: Query<(), With<IrrRoot>>, fonts: Res<crate::style::Fonts>) {
    let (Ok(root), true) = (root.single(), done.is_empty()) else {
        return;
    };
    commands.entity(root).with_children(|r| {
        r.spawn((
            IrrRoot,
            Node {
                width: Val::Px(920.0),
                height: Val::Px(600.0),
                padding: UiRect::all(Val::Px(14.0)),
                border: UiRect::all(Val::Px(6.0)),
                flex_direction: FlexDirection::Column,
                display: Display::None,
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(BEIGE),
            BorderColor::all(BEIGE_DARK),
        ))
        .with_children(|b| {
            b.spawn(Node { justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, margin: UiRect::bottom(Val::Px(10.0)), ..default() })
                .with_children(|h| {
                    h.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(10.0), ..default() }).with_children(|l| {
                        l.spawn((Node { width: Val::Px(10.0), height: Val::Px(10.0), ..default() }, BackgroundColor(BRIGHT)));
                        l.spawn(text(&fonts, "VELORA  IRRADIATOR IR-90", 18.0, INK));
                    });
                    h.spawn((
                        IrrClose,
                        RelativeCursorPosition::default(),
                        Node { padding: UiRect::axes(Val::Px(16.0), Val::Px(5.0)), border: UiRect::all(Val::Px(2.0)), ..default() },
                        BackgroundColor(BEIGE_DARK),
                        BorderColor::all(INK),
                    ))
                    .with_children(|c| {
                        c.spawn(text(&fonts, "Назад", 16.0, Color::WHITE));
                    });
                });
            b.spawn((
                Node {
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(10.0),
                    padding: UiRect::all(Val::Px(12.0)),
                    border: UiRect::all(Val::Px(3.0)),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BackgroundColor(BLACK), crate::term_fx::CrtScreen::default(),
                BorderColor::all(Color::srgb_u8(0x3a, 0x35, 0x28)),
            ))
            .with_children(|s| {
                // Окно камеры: A + B → результат.
                s.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        row_gap: Val::Px(6.0),
                        padding: UiRect::all(Val::Px(10.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        ..default()
                    },
                    BorderColor::all(DIM),
                ))
                .with_children(|w| {
                    w.spawn(text(&fonts, "> КАМЕРА ОБЛУЧЕНИЯ", 18.0, BRIGHT));
                    w.spawn(Node { align_items: AlignItems::FlexStart, column_gap: Val::Px(6.0), ..default() }).with_children(|row| {
                        let sign = |row: &mut ChildSpawnerCommands, s: &str, font: Option<Handle<Font>>| {
                            let mut f = fonts.text(40.0);
                            if let Some(font) = font {
                                f.font = font.into();
                            }
                            row.spawn((Text::new(s), f, TextColor(GREEN), Node { height: Val::Px(CELL_PX), align_items: AlignItems::Center, ..default() }));
                        };
                        cell(row, &fonts, 0);
                        sign(row, "+", None);
                        cell(row, &fonts, 1);
                        sign(row, "→", Some(fonts.symbol.clone()));
                        cell(row, &fonts, 2);
                    });
                    w.spawn(text(&fonts, "Нажми на ячейку и выбери предмет. Можно и бросить его (Q) в левое отверстие.", 13.0, DIM));
                });
                // Кнопки.
                s.spawn(Node { justify_content: JustifyContent::Center, column_gap: Val::Px(14.0), ..default() }).with_children(|row| {
                    button(row, &fonts, IrrButton::Run, "СТАРТ");
                    button(row, &fonts, IrrButton::Table, "ТАБЛИЦА");
                    button(row, &fonts, IrrButton::Back, "ВЕРНУТЬ");
                });
                s.spawn(Node { justify_content: JustifyContent::SpaceBetween, column_gap: Val::Px(16.0), ..default() }).with_children(|row| {
                    row.spawn((StatusText, text(&fonts, "", 15.0, BRIGHT)));
                    row.spawn((ResultText, text(&fonts, "", 15.0, GREEN)));
                });
                // Журнал реакций по рядам таблицы, в две колонки.
                s.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(8.0), border: UiRect::top(Val::Px(1.0)), padding: UiRect::top(Val::Px(8.0)), ..default() })
                    .insert(BorderColor::all(DIM))
                    .with_children(|r| {
                        r.spawn(Node { column_gap: Val::Px(8.0), align_items: AlignItems::Center, ..default() }).with_children(|t| {
                            t.spawn(text(&fonts, "> ЖУРНАЛ РЕАКЦИЙ", 18.0, BRIGHT));
                            for p in 0..3 {
                                button(t, &fonts, IrrButton::Page(p), &format!("РЯД {}", p + 2));
                            }
                        });
                        r.spawn((Journal, Node { flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(16.0), row_gap: Val::Px(7.0), ..default() }));
                    });
                // Выбор предмета: поверх экрана.
                s.spawn((
                    Picker,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(0.0),
                        right: Val::Px(0.0),
                        top: Val::Px(0.0),
                        bottom: Val::Px(0.0),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(10.0),
                        padding: UiRect::all(Val::Px(14.0)),
                        display: Display::None,
                        ..default()
                    },
                    BackgroundColor(BLACK),
                    ZIndex(10),
                ))
                .with_children(|p| {
                    p.spawn(Node { justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, ..default() }).with_children(|h| {
                        h.spawn((PickerTitle, text(&fonts, "", 18.0, BRIGHT)));
                        h.spawn(Node { column_gap: Val::Px(10.0), ..default() }).with_children(|bb| {
                            button(bb, &fonts, IrrButton::PickClear, "УБРАТЬ");
                            button(bb, &fonts, IrrButton::PickCancel, "ОТМЕНА");
                        });
                    });
                    p.spawn(text(&fonts, "ЛКМ — положить всю стопку, ПКМ — по одной штуке.", 13.0, DIM));
                    p.spawn((PickerGrid, Node { flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(6.0), row_gap: Val::Px(6.0), ..default() }));
                });
            });
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn window_input(
    mouse: Res<ButtonInput<MouseButton>>,
    mut books: ResMut<Books>,
    mut term: ResMut<Terminal>,
    mut irr: Query<&mut Chamber>,
    mut inv: ResMut<crate::inventory::Inventory>,
    buttons: Query<(&IrrButton, &RelativeCursorPosition)>,
    cells: Query<(&CellButton, &RelativeCursorPosition)>,
    picks: Query<(&PickItem, &RelativeCursorPosition)>,
    close: Query<&RelativeCursorPosition, With<IrrClose>>,
    mut gain: MessageWriter<Gain>,
    player: Query<&Transform, With<crate::player::Player>>,
    mut was: Local<Option<Entity>>,
) {
    // Первый кадр после открытия (в том числе возврат из таблицы) клики не принимает.
    let fresh = books.irr != *was;
    *was = books.irr;
    let Some(e) = books.irr else {
        term.pick = None;
        return;
    };
    let Ok(mut ch) = irr.get_mut(e) else {
        books.irr = None;
        return;
    };
    if fresh {
        term.pick = None;
        return;
    }
    let (left, right) = (mouse.just_pressed(MouseButton::Left), mouse.just_pressed(MouseButton::Right));
    if !left && !right {
        return;
    }
    let at = player.single().map(|t| t.translation).unwrap_or_default();
    let mut back = |s: Stack| {
        gain.write(Gain { item: s.item, count: s.count, at, wear: s.wear, mods: Some(s.mods) });
    };
    let pressed = buttons.iter().find(|(_, c)| c.cursor_over()).map(|(b, _)| *b);
    if left && close.iter().any(|c| c.cursor_over()) {
        books.irr = None;
        term.pick = None;
        return;
    }

    // Открыт выбор предмета: работают только его плитки и кнопки.
    if let Some(slot) = term.pick {
        if let Some((p, _)) = picks.iter().find(|(_, c)| c.cursor_over()) {
            let Some(st) = inv.slots.get(p.0).copied().flatten() else { return };
            if ch.run > 0.0 {
                return;
            }
            let n = if right { 1 } else { st.count };
            // В ячейке другой предмет — он возвращается в инвентарь.
            if let Some(old) = ch.slots[slot]
                && !old.same(&st)
            {
                ch.slots[slot] = None;
                back(old);
            }
            match &mut ch.slots[slot] {
                Some(s) => s.count += n,
                None => ch.slots[slot] = Some(Stack { count: n, ..st }),
            }
            inv.slots[p.0] = (st.count > n).then_some(Stack { count: st.count - n, ..st });
            term.line.clear();
            // ЛКМ кладёт и закрывает выбор, ПКМ — можно добавлять дальше.
            if left {
                term.pick = None;
            }
            return;
        }
        if left {
            match pressed {
                Some(IrrButton::PickClear) => {
                    if ch.run <= 0.0
                        && let Some(s) = ch.slots[slot].take()
                    {
                        back(s);
                    }
                    term.pick = None;
                }
                Some(IrrButton::PickCancel) => term.pick = None,
                _ => {}
            }
        }
        return;
    }
    if !left {
        return;
    }
    if let Some((c, _)) = cells.iter().find(|(_, r)| r.cursor_over()) {
        if ch.run > 0.0 {
            term.line = "ИДЁТ ОБЛУЧЕНИЕ, КАМЕРА ЗАКРЫТА".into();
        } else {
            term.pick = Some(c.0);
        }
        return;
    }
    let Some(b) = pressed else {
        return;
    };
    match b {
        IrrButton::Run => start(&mut ch, &mut term),
        IrrButton::Back if ch.run <= 0.0 => {
            for s in ch.slots.iter_mut().filter_map(Option::take) {
                back(s);
            }
            term.line = "КАМЕРА ПУСТА".into();
        }
        IrrButton::Back | IrrButton::PickClear | IrrButton::PickCancel => {}
        IrrButton::Table => {
            books.irr = None;
            books.table_from_irr = Some(e);
            books.table = true;
        }
        IrrButton::Page(p) => term.page = p,
    }
}

/// Название ингредиента для журнала: у элемента — полное имя (не символ: «Lb» игроку ничего не говорит).
fn ingredient(id: &str, n: u32) -> String {
    let name = match Item::from_id(id) {
        Some(Item::Element(e)) => element(e).map_or("?".into(), |e| e.name.clone()),
        Some(i) => i.name().to_string(),
        None => id.to_string(),
    };
    if n > 1 { format!("{name} x{n}") } else { name }
}

/// Следующая реакция по порядку: её рецепт открыт, остальные закрыты, пока не сделана эта.
fn next_open(t: &Larbador) -> Option<u8> {
    reactions().iter().find(|r| !r.secret && !t.found.contains(&r.out)).map(|r| r.out)
}

/// ПКМ по открытому рецепту в журнале — закрепить его на экране (как рецепты крафта).
fn pin_journal(
    mouse: Res<ButtonInput<MouseButton>>,
    books: Res<Books>,
    entries: Query<(&JournalEntry, &RelativeCursorPosition)>,
    mut pins: ResMut<crate::craft::pins::Pins>,
    mut notice: ResMut<crate::inventory::Notice>,
) {
    if books.irr.is_none() || !mouse.just_pressed(MouseButton::Right) {
        return;
    }
    if let Some((e, _)) = entries.iter().find(|(_, c)| c.cursor_over()) {
        pins.click(Item::Element(e.0), &mut notice);
    }
}

/// Строки журнала для ряда `row` (1..=3 — ряды 2..4 таблицы; тайные клетки — в ряду 4, если открыты).
/// Последнее поле — клетка, если рецепт открыт (его можно закрепить).
fn journal(row: u8, t: &Larbador) -> Vec<(String, String, bool, Option<u8>)> {
    let next = next_open(t);
    reactions()
        .iter()
        .filter_map(|r| {
            let e = element(r.out)?;
            let (_, y) = e.cell();
            let here = if e.secret() { row == 3 && t.found.contains(&e.n) } else { y == row };
            if !here {
                return None;
            }
            let known = t.found.contains(&e.n);
            let open = next == Some(e.n);
            let head = format!("[{:>2}] {}", e.n, if known { format!("{} {}", e.sym, e.name) } else if open { "??? · ПКМ: закрепить".into() } else { "???".into() });
            let body = if known || open {
                format!("{} + {} = {}", ingredient(&r.a.0, r.a.1), ingredient(&r.b.0, r.b.1), if known { e.name.as_str() } else { "?" })
            } else if r.secret {
                "████████ ЗАПИСЬ ЗАЧЁРКНУТА ████████".into()
            } else {
                format!("Закрыто. {}", r.hint)
            };
            Some((head, body, known || open, (known || open).then_some(e.n)))
        })
        .collect()
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw_window(
    mut commands: Commands,
    (time, books, ui, term, t, inv): (Res<Time>, Res<Books>, Res<InventoryUi>, Res<Terminal>, Res<Larbador>, Res<crate::inventory::Inventory>),
    irr: Query<&Chamber>,
    icons: Option<Res<ItemIcons>>,
    fonts: Res<crate::style::Fonts>,
    mut root: Query<&mut Node, (With<IrrRoot>, Without<Picker>)>,
    mut picker: Query<&mut Node, (With<Picker>, Without<IrrRoot>)>,
    mut cell_icons: Query<(&CellIcon, &mut ImageNode, &mut Visibility)>,
    mut boxes: Query<(&CellBox, &mut BorderColor)>,
    mut texts: Query<
        (&mut Text, Option<&CellMark>, Option<&CellCount>, Option<&CellName>, Has<StatusText>, Has<PickerTitle>),
        Or<(With<CellMark>, With<CellCount>, With<CellName>, With<StatusText>, With<ResultText>, With<PickerTitle>)>,
    >,
    mut buttons: Query<(&IrrButton, &mut BackgroundColor, &Children)>,
    mut btn_text: Query<&mut TextColor, (Without<CellName>, Without<CellMark>)>,
    (journal_root, grid): (Query<Entity, With<Journal>>, Query<Entity, With<PickerGrid>>),
    (mut last, mut last_grid): (Local<Option<(usize, usize)>>, Local<Option<Vec<(usize, Stack)>>>),
) {
    if ui.closing() {
        return;
    }
    let ch = books.irr.and_then(|e| irr.get(e).ok());
    let on = ch.is_some() && ui.open;
    for mut n in &mut root {
        let want = if on { Display::Flex } else { Display::None };
        if n.display != want {
            n.display = want;
        }
    }
    let (Some(ch), true) = (ch, on) else {
        *last = None;
        *last_grid = None;
        return;
    };

    // Ячейка результата: во время реакции пусто, сразу после — что вышло, иначе известная
    // реакция показывает свой элемент, неизвестная — «?».
    let result: Option<Stack> = if ch.run > 0.0 {
        None
    } else if ch.flash > 0.0
        && let Some(n) = ch.last
    {
        Some(Stack::new(if n > 0 { Item::Element(n) } else { Item::Slag }, 1))
    } else {
        match react(&ch.view()) {
            Outcome::Element { out, .. } if t.found.contains(&out) => Some(Stack::new(Item::Element(out), 1)),
            _ => None,
        }
    };
    let shown = |i: usize| if i < 2 { ch.slots[i] } else { result };
    for (c, mut img, mut vis) in &mut cell_icons {
        let st = shown(c.0);
        vis.set_if_neq(if st.is_some() { Visibility::Inherited } else { Visibility::Hidden });
        if let (Some(st), Some(icons)) = (st, icons.as_ref())
            && img.image != *icons.of(&st)
        {
            img.image = icons.of(&st).clone();
        }
    }
    for (c, mut border) in &mut boxes {
        let lit = term.pick == Some(c.0) || (c.0 == 2 && ch.run > 0.0 && ((time.elapsed_secs() * 4.0) as u32).is_multiple_of(2));
        let want = BorderColor::all(if lit { BRIGHT } else if c.0 == 2 { GREEN } else { DIM.mix(&GREEN, 0.6) });
        if *border != want {
            *border = want;
        }
    }

    let status = if ch.run > 0.0 {
        let k = ((1.0 - ch.run / RUN_SECS) * 12.0) as usize;
        let dots = ".".repeat((time.elapsed_secs() * 3.0) as usize % 4);
        format!("ОБЛУЧЕНИЕ [{}{}]{dots}", "█".repeat(k), "░".repeat(12 - k.min(12)))
    } else {
        "ГОТОВ К ЗАПУСКУ".into()
    };
    let label = |i: usize| match i {
        _ if i < 2 => ["A", "B"][i].to_string(),
        _ => "результат".into(),
    };
    for (mut txt, mark, count, name, is_status, is_title) in &mut texts {
        let want = if let Some(m) = mark {
            match (m.0, shown(m.0)) {
                (_, Some(_)) => String::new(),
                (2, None) if ch.run > 0.0 => "…".into(),
                (2, None) if ch.slots.iter().any(Option::is_some) => "?".into(),
                (2, None) => String::new(),
                (_, None) => "+".into(),
            }
        } else if let Some(c) = count {
            shown(c.0).filter(|s| s.count > 1).map_or(String::new(), |s| format!("x{}", s.count))
        } else if let Some(n) = name {
            shown(n.0).map_or(label(n.0), |s| s.name())
        } else if is_status {
            status.clone()
        } else if is_title {
            term.pick.map_or(String::new(), |i| format!("> ПРЕДМЕТ ДЛЯ ЯЧЕЙКИ {}", label(i)))
        } else {
            term.line.clone()
        };
        if txt.0 != want {
            txt.0 = want;
        }
    }
    for (b, mut bg, kids) in &mut buttons {
        let active = matches!(b, IrrButton::Page(p) if *p == term.page) || (*b == IrrButton::Run && ch.run > 0.0);
        bg.set_if_neq(BackgroundColor(if active { GREEN } else { Color::NONE }));
        for k in kids.iter() {
            if let Ok(mut c) = btn_text.get_mut(k) {
                c.set_if_neq(TextColor(if active { BLACK } else { GREEN }));
            }
        }
    }

    // Выбор предмета: плитки — клетки инвентаря с предметами.
    for mut n in &mut picker {
        let want = if term.pick.is_some() { Display::Flex } else { Display::None };
        if n.display != want {
            n.display = want;
        }
    }
    let items: Vec<(usize, Stack)> = inv.slots.iter().enumerate().filter_map(|(i, s)| s.map(|s| (i, s))).collect();
    if term.pick.is_none() {
        *last_grid = None;
    } else if last_grid.as_ref() != Some(&items)
        && let (Ok(g), Some(icons)) = (grid.single(), icons.as_ref())
    {
        commands.entity(g).despawn_children();
        commands.entity(g).with_children(|g| {
            for (i, st) in &items {
                g.spawn((
                    PickItem(*i),
                    RelativeCursorPosition::default(),
                    Node {
                        width: Val::Px(90.0),
                        height: Val::Px(86.0),
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        padding: UiRect::all(Val::Px(4.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BorderColor::all(DIM),
                ))
                .with_children(|p| {
                    p.spawn(Node { width: Val::Px(44.0), height: Val::Px(44.0), ..default() }).with_children(|ic| {
                        ic.spawn((ImageNode::new(icons.of(st).clone()), Node { width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }));
                        if st.count > 1 {
                            ic.spawn((
                                text(&fonts, &format!("{}", st.count), 13.0, BRIGHT),
                                Node { position_type: PositionType::Absolute, right: Val::Px(-6.0), bottom: Val::Px(-4.0), ..default() },
                            ));
                        }
                    });
                    p.spawn((text(&fonts, &st.name(), 11.0, GREEN), TextLayout::justify(Justify::Center)));
                });
            }
        });
        *last_grid = Some(items);
    }

    let sig = (term.page, t.found.len());
    if last.as_ref() != Some(&sig)
        && let Ok(j) = journal_root.single()
    {
        *last = Some(sig);
        commands.entity(j).despawn_children();
        let lines = journal(term.page as u8 + 1, &t);
        commands.entity(j).with_children(|l| {
            for (head, body, known, pin) in lines {
                let mut row = l.spawn((Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(1.0), width: Val::Px(420.0), ..default() }, RelativeCursorPosition::default()));
                if let Some(n) = pin {
                    row.insert(JournalEntry(n));
                }
                row.with_children(|e| {
                    e.spawn(text(&fonts, &head, 14.0, if known { BRIGHT } else { GREEN }));
                    e.spawn(text(&fonts, &format!("  {body}"), 12.0, if known { GREEN } else { DIM }));
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::larbador::{CELLS, Get, table};

    #[test]
    fn reactions_data_is_valid() {
        let all = parse(include_str!("../assets/config/reactions.ron")).unwrap();
        for r in &all {
            for (id, n) in [&r.a, &r.b] {
                assert!(Item::from_id(id).is_some(), "нет предмета {id}");
                assert!(*n >= 1);
            }
            assert!(element(r.out).is_some(), "нет клетки {}", r.out);
            assert_ne!(r.a.0, r.b.0);
        }
        // Каждую клетку, которая не добывается, можно получить ровно одной реакцией.
        for e in &table().elements {
            let n = all.iter().filter(|r| r.out == e.n).count();
            let want = usize::from(!matches!(e.get, Get::Ore(_)));
            assert_eq!(n, want, "клетка {} {}", e.n, e.name);
        }
        // Тайные клетки и часть поздних — зачёркнуты.
        assert!(all.iter().filter(|r| r.out > CELLS).all(|r| r.secret));
    }

    #[test]
    fn whole_table_can_be_reached() {
        // Начинаем с добываемых элементов и повторяем реакции, пока открывается новое.
        let mut have: std::collections::HashSet<u8> =
            table().elements.iter().filter(|e| matches!(e.get, Get::Ore(_))).map(|e| e.n).collect();
        loop {
            let before = have.len();
            for r in reactions() {
                let ok = [&r.a.0, &r.b.0].iter().all(|id| match Item::from_id(id) {
                    Some(Item::Element(n)) => have.contains(&n),
                    _ => true,
                });
                if ok {
                    have.insert(r.out);
                }
            }
            if have.len() == before {
                break;
            }
        }
        assert_eq!(have.len(), table().elements.len());
    }

    #[test]
    fn react_ignores_order_and_keeps_leftovers() {
        let sl = Item::Element(3);
        let amber = Item::Ore(crate::camp::ore::Mineral::Amber);
        assert_eq!(react(&[Some((amber, 5)), Some((sl, 1))]), Outcome::Element { take: [2, 1], out: 9 });
        assert_eq!(react(&[Some((sl, 1)), Some((amber, 1))]), Outcome::Slag, "янтаря мало");
        assert_eq!(react(&[Some((sl, 1)), None]), Outcome::Slag);
        assert_eq!(react(&[None, None]), Outcome::Empty);
    }

    #[test]
    fn chamber_holds_two_kinds() {
        let mut c = Chamber::default();
        assert!(c.put(Stack::new(Item::Element(3), 1)));
        assert!(c.put(Stack::new(Item::Ore(crate::camp::ore::Mineral::Amber), 1)));
        assert!(c.put(Stack::new(Item::Ore(crate::camp::ore::Mineral::Amber), 2)));
        assert_eq!(c.slots[1].unwrap().count, 3);
        assert!(!c.put(Stack::new(Item::Coin, 1)), "третьего вида нет места");
        c.run = 1.0;
        assert!(!c.put(Stack::new(Item::Element(3), 1)), "во время реакции закрыто");
    }

    #[test]
    fn holes_are_on_the_front() {
        let i = hole(INTAKE_X);
        let o = hole(OUTLET_X);
        assert!(i.x < 0.0 && o.x > 0.0);
        assert!((i.z - crate::cabinet::HZ).abs() < 1e-4);
    }
}
