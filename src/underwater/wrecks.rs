//! Обломки ORION-9: место на область карты, один меш обломков, ящики с добычей, терминал и записки.

use super::data::*;
use super::decor_mesh::{Geo, UwMats};
use super::interact::{Dice, copy, give};
use super::placement::rng;
use super::{Changes, UwPiece};
use crate::drops::{Interact, ray_hit};
use crate::inventory::{DropItem, Gain, Inventory, Item, Notice};
use crate::nature::models::Rng;
use crate::nature::Obstacles;
use crate::player::PlayerCamera;
use crate::style::Fonts;
use crate::world::terrain;
use bevy::camera::visibility::NoAutoAabb;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::collections::HashSet;
use std::f32::consts::TAU;

/// Место обломков: номер, центр и что на нём стоит.
#[derive(Clone)]
pub struct Site {
    pub id: u32,
    pub pos: Vec3,
    pub layout: Layout,
    pub entity: Option<Entity>,
}

#[derive(Clone, Default)]
pub struct Layout {
    /// Обломки: вид, место, поворот.
    pub debris: Vec<(u32, Vec3, f32)>,
    pub crates: Vec<(Vec3, f32)>,
    pub terminal: Option<Vec3>,
}

/// Все места мира (считаются один раз на зерно).
#[derive(Resource, Default)]
pub struct Sites {
    pub ready: bool,
    pub list: Vec<Site>,
}

/// Раскладка места: чистая функция от номера и рельефа.
pub fn layout(seed: u64, pos: Vec3, height: impl Fn(f32, f32) -> f32) -> Layout {
    let mut r = rng(&[seed, 600]);
    let mut out = Layout::default();
    let mut used: Vec<Vec2> = Vec::new();
    let mut spot = |r: &mut Rng, lo: f32, hi: f32, gap: f32| {
        let mut at = pos.xz();
        for _ in 0..24 {
            at = pos.xz() + Vec2::from_angle(r.range(0.0, TAU)) * r.range(lo, hi);
            if used.iter().all(|u| u.distance(at) > gap) {
                break;
            }
        }
        used.push(at);
        Vec3::new(at.x, height(at.x, at.y), at.y)
    };
    let n = 3 + (r.next() * 6.0) as u32;
    for k in 0..n.min(8) {
        // Первый обломок — большой, посередине.
        let (p, kind) = if k == 0 { (spot(&mut r, 0.0, 0.4, 0.0), 0) } else { (spot(&mut r, 1.8, WRECK_RADIUS - 1.2, 1.5), (r.next() * 5.0) as u32 % 5) };
        out.debris.push((kind, p, r.range(0.0, TAU)));
    }
    let n = 1 + (r.next() * 3.0) as u32;
    for _ in 0..n.min(3) {
        let p = spot(&mut r, 1.6, WRECK_RADIUS - 1.0, 1.3);
        out.crates.push((p, r.range(0.0, TAU)));
    }
    if r.next() < TERMINAL_CHANCE {
        out.terminal = Some(spot(&mut r, 1.6, WRECK_RADIUS - 1.0, 1.3));
    }
    out
}

const PLATE: [f32; 3] = [0.34, 0.36, 0.40];
const DARK: [f32; 3] = [0.20, 0.21, 0.25];
const RUST: [f32; 3] = [0.46, 0.27, 0.17];
const LAMPS: [[f32; 3]; 3] = [[1.0, 0.25, 0.18], [0.25, 1.0, 0.55], [1.0, 0.72, 0.2]];

fn lamp(g: &mut Geo, at: Vec3, r: &mut Rng) {
    g.glow = 1.0;
    g.tag = [1.0, r.next()];
    g.cuboid(at, Vec3::splat(0.05), Quat::IDENTITY, LAMPS[(r.next() * 3.0) as usize % 3]);
    g.glow = 0.0;
    g.tag = [0.0; 2];
}

/// Меш места, координаты от его центра.
pub fn site_geo(site: &Site) -> Geo {
    let mut g = Geo::default();
    let mut r = rng(&[site.id as u64, 601]);
    for (k, (kind, p, yaw)) in site.layout.debris.iter().enumerate() {
        let at = *p - site.pos;
        let q = Quat::from_rotation_y(*yaw);
        let tone = |r: &mut Rng| if r.next() < 0.35 { RUST } else if r.next() < 0.5 { PLATE } else { DARK };
        match (k, kind) {
            // Кусок корпуса: рёбра дугой и обшивка.
            (0, _) => {
                for rib in 0..4 {
                    let z = rib as f32 * 0.9 - 1.35;
                    for s in 0..6 {
                        let a = 0.15 + s as f32 * 0.42;
                        let pt = |a: f32| at + q * Vec3::new(a.cos() * 1.7, a.sin() * 1.5 - 0.15, z);
                        g.tube(pt(a), pt(a + 0.44), 0.09, 0.09, 5, if s % 2 == 0 { DARK } else { RUST }, DARK);
                        if rib < 3 && r.next() < 0.5 {
                            let m = a + 0.21;
                            let c = at + q * Vec3::new(m.cos() * 1.66, m.sin() * 1.46 - 0.15, z + 0.45);
                            let rot = q * Quat::from_rotation_z(m - std::f32::consts::FRAC_PI_2);
                            let t = tone(&mut r);
                            g.cuboid(c, Vec3::new(0.34, 0.035, 0.43), rot, t);
                        }
                    }
                }
                lamp(&mut g, at + q * Vec3::new(0.0, 1.5, 0.45), &mut r);
            }
            // Лист обшивки, воткнутый в дно.
            (_, 0) => {
                let rot = q * Quat::from_rotation_x(r.range(0.3, 1.0));
                let t = tone(&mut r);
                g.cuboid(at + Vec3::Y * 0.35, Vec3::new(0.8, 0.05, 0.6), rot, t);
                for x in [-0.6, 0.0, 0.6] {
                    g.cuboid(at + Vec3::Y * 0.35 + rot * Vec3::new(x, 0.07, 0.0), Vec3::new(0.05, 0.03, 0.55), rot, DARK);
                }
            }
            // Одинокое ребро.
            (_, 1) => {
                for s in 0..5 {
                    let pt = |k: f32| at + q * Vec3::new((k * 0.5).cos() * 1.1, (k * 0.5).sin() * 1.2, 0.0);
                    g.tube(pt(s as f32), pt(s as f32 + 1.02), 0.08, 0.075, 5, if s % 2 == 0 { RUST } else { DARK }, DARK);
                }
            }
            // Труба с фланцами.
            (_, 2) => {
                let d = q * Vec3::X;
                let (a, b) = (at - d * 1.1 + Vec3::Y * 0.16, at + d * 1.1 + Vec3::Y * 0.3);
                g.tube(a, b, 0.17, 0.17, 7, PLATE, [0.05, 0.05, 0.06]);
                for k in [0.12, 0.5, 0.88] {
                    let m = a.lerp(b, k);
                    g.tube(m - d * 0.05, m + d * 0.05, 0.23, 0.23, 7, RUST, RUST);
                }
            }
            // Гнутая антенна.
            (_, 3) => {
                let bend = q * Vec3::new(0.7, 1.0, 0.0);
                let (a, b) = (at, at + Vec3::Y * 1.1);
                g.tube(a, b, 0.07, 0.05, 5, DARK, DARK);
                g.tube(b, b + bend * 0.7, 0.045, 0.03, 5, PLATE, PLATE);
                g.ball(b + bend * 0.75, Vec3::new(0.34, 0.14, 0.34), 4, 8, -0.2, |_| PLATE);
                lamp(&mut g, b + Vec3::Y * 0.08, &mut r);
            }
            // Блок приборов.
            _ => {
                let rot = q * Quat::from_rotation_z(r.range(-0.3, 0.3));
                let t = tone(&mut r);
                g.cuboid(at + Vec3::Y * 0.3, Vec3::new(0.5, 0.35, 0.4), rot, t);
                g.cuboid(at + Vec3::Y * 0.3 + rot * Vec3::new(0.0, 0.05, 0.42), Vec3::new(0.35, 0.2, 0.03), rot, DARK);
                lamp(&mut g, at + Vec3::Y * 0.3 + rot * Vec3::new(0.2, 0.1, 0.46), &mut r);
            }
        }
    }
    if let Some(p) = site.layout.terminal {
        let at = p - site.pos;
        let q = Quat::from_rotation_y(site.pos.x + site.pos.z);
        g.cuboid(at + Vec3::Y * 0.4, Vec3::new(0.25, 0.45, 0.2), q, DARK);
        g.cuboid(at + Vec3::Y * 0.95, Vec3::new(0.32, 0.22, 0.08), q * Quat::from_rotation_x(-0.3), PLATE);
        g.glow = 0.9;
        g.tag = [0.0, 0.5];
        g.cuboid(at + Vec3::Y * 0.96 + q * Vec3::Z * 0.09, Vec3::new(0.24, 0.14, 0.02), q * Quat::from_rotation_x(-0.3), [0.2, 0.75, 0.6]);
        g.glow = 0.0;
    }
    g
}

/// Препятствия места: игрок не проплывает сквозь крупное.
pub fn add_obstacles(site: &Site, obstacles: &mut Obstacles) {
    for (k, (kind, p, yaw)) in site.layout.debris.iter().enumerate() {
        if k == 0 {
            for side in [-1.0, 1.0] {
                let c = *p + Quat::from_rotation_y(*yaw) * Vec3::X * side * 1.6;
                obstacles.add_furniture(c.xz(), 0.35, p.y - 1.0, p.y + 0.9);
            }
        } else if *kind == 4 || *kind == 2 {
            obstacles.add_furniture(p.xz(), 0.45, p.y - 1.0, p.y + 0.6);
        }
    }
    for (p, _) in &site.layout.crates {
        obstacles.add_furniture(p.xz(), 0.4, p.y - 1.0, p.y + 0.55);
    }
}

#[derive(Component)]
pub struct Crate {
    id: u32,
    opened: bool,
}

#[derive(Component)]
pub struct Terminal(u32);

#[derive(Resource)]
pub struct CrateMeshes {
    closed: Handle<Mesh>,
    open: Handle<Mesh>,
}

pub fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, fonts: Res<Fonts>) {
    let body = |g: &mut Geo| {
        g.cuboid(Vec3::Y * 0.22, Vec3::new(0.42, 0.22, 0.3), Quat::IDENTITY, [0.30, 0.36, 0.38]);
        for x in [-0.3, 0.3] {
            g.cuboid(Vec3::new(x, 0.22, 0.0), Vec3::new(0.05, 0.235, 0.315), Quat::IDENTITY, RUST);
        }
    };
    let lid = |g: &mut Geo, at: Vec3, rot: Quat| {
        g.cuboid(at, Vec3::new(0.44, 0.05, 0.32), rot, [0.40, 0.46, 0.48]);
        g.cuboid(at + rot * Vec3::Y * 0.06, Vec3::new(0.2, 0.015, 0.1), rot, [0.85, 0.55, 0.16]);
    };
    let mut a = Geo::default();
    body(&mut a);
    lid(&mut a, Vec3::Y * 0.48, Quat::IDENTITY);
    a.glow = 0.9;
    a.tag = [1.0, 0.3];
    a.cuboid(Vec3::new(0.0, 0.3, 0.31), Vec3::splat(0.04), Quat::IDENTITY, LAMPS[1]);
    let mut b = Geo::default();
    body(&mut b);
    b.cuboid(Vec3::Y * 0.441, Vec3::new(0.36, 0.004, 0.24), Quat::IDENTITY, [0.05, 0.06, 0.07]);
    lid(&mut b, Vec3::new(0.0, 0.62, -0.4), Quat::from_rotation_x(-1.9));
    commands.insert_resource(CrateMeshes { closed: meshes.add(a.build(0.0).0), open: meshes.add(b.build(0.0).0) });

    // Окно записки.
    commands
        .spawn((
            NotePanel,
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), align_items: AlignItems::Center, justify_content: JustifyContent::Center, ..default() },
            GlobalZIndex(60),
            Visibility::Hidden,
        ))
        .with_children(|c| {
            c.spawn((
                Node {
                    width: Val::Px(520.0),
                    padding: UiRect::all(Val::Px(24.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(18.0),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.03, 0.035, 0.05, 0.94)),
                BorderColor::all(Color::srgb(0.2, 0.55, 0.5)),
            ))
            .with_children(|p| {
                p.spawn((NoteText, Text::new(""), fonts.text(20.0), TextColor(Color::srgb(0.75, 0.95, 0.88))));
                p.spawn((Text::new("E или Esc — закрыть"), fonts.text(14.0), TextColor(Color::srgb(0.45, 0.5, 0.55))));
            });
        });
}

/// Раз в полсекунды: меши мест, ящики и терминалы рядом.
#[allow(clippy::too_many_arguments)]
pub fn stream(
    mut commands: Commands,
    time: Res<Time>,
    cam: Query<&GlobalTransform, With<PlayerCamera>>,
    changes: Res<Changes>,
    mut sites: ResMut<Sites>,
    (mats, crates): (Res<UwMats>, Res<CrateMeshes>),
    mut meshes: ResMut<Assets<Mesh>>,
    near_crates: Query<(Entity, &Crate)>,
    terminals: Query<(Entity, &Terminal)>,
    mut wait: Local<f32>,
) {
    *wait -= time.delta_secs();
    let Ok(cam) = cam.single() else { return };
    if *wait > 0.0 || !sites.ready {
        return;
    }
    *wait = 0.5;
    let eye = cam.translation();
    for s in &mut sites.list {
        let d = s.pos.distance(eye);
        match s.entity {
            None if d < WRECK_DIST => {
                let (mesh, aabb) = site_geo(s).build(0.1);
                let e = commands
                    .spawn((UwPiece, Mesh3d(meshes.add(mesh)), MeshMaterial3d(mats.0[0].clone()), Transform::from_translation(s.pos), aabb, NoAutoAabb, NotShadowCaster))
                    .id();
                s.entity = Some(e);
            }
            Some(e) if d > WRECK_DIST + 16.0 => {
                commands.entity(e).despawn();
                s.entity = None;
            }
            _ => {}
        }
        let want = d < CRATE_DIST;
        for (k, (p, yaw)) in s.layout.crates.iter().enumerate() {
            let id = s.id * 4 + k as u32;
            let have = near_crates.iter().find(|(_, c)| c.id == id);
            match have {
                Some((e, _)) if !want => commands.entity(e).despawn(),
                None if want => {
                    let opened = changes.crates.contains(&id);
                    let mesh = if opened { &crates.open } else { &crates.closed };
                    commands.spawn((
                        UwPiece,
                        Crate { id, opened },
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(mats.0[0].clone()),
                        Transform::from_translation(*p).with_rotation(Quat::from_rotation_y(*yaw)),
                        NotShadowCaster,
                    ));
                }
                _ => {}
            }
        }
        if let Some(p) = s.layout.terminal {
            match terminals.iter().find(|(_, t)| t.0 == s.id) {
                Some((e, _)) if !want => commands.entity(e).despawn(),
                None if want => {
                    commands.spawn((UwPiece, Terminal(s.id), Transform::from_translation(p + Vec3::Y * 0.9), Visibility::Hidden));
                }
                _ => {}
            }
        }
    }
}

pub fn aim(cam: Query<&GlobalTransform, With<PlayerCamera>>, crates: Query<(Entity, &Crate, &Transform)>, terminals: Query<(Entity, &Transform), With<Terminal>>, mut interact: ResMut<Interact>) {
    let Ok(cam) = cam.single() else { return };
    for (e, c, tf) in &crates {
        if !c.opened
            && let Some(d) = ray_hit(cam, tf.translation + Vec3::Y * 0.28, 0.5)
        {
            interact.offer(e, d, "[E] Открыть ящик".into());
        }
    }
    for (e, tf) in &terminals {
        if let Some(d) = ray_hit(cam, tf.translation, 0.4) {
            interact.offer(e, d, "[E] Прочитать запись".into());
        }
    }
}

/// Один взвешенный выбор.
pub fn pick<'a>(table: &'a [Loot], r: &mut Rng) -> &'a Loot {
    let total: f32 = table.iter().map(|l| l.weight).sum();
    let mut x = r.next() * total;
    for l in table {
        x -= l.weight;
        if x < 0.0 {
            return l;
        }
    }
    &table[table.len() - 1]
}

/// Что в ящике: обычное всегда, редкое — иногда.
pub fn roll(r: &mut Rng) -> Vec<(Item, u32)> {
    let take = |t: &[Loot], r: &mut Rng| {
        let l = pick(t, r);
        let (a, b) = l.count;
        (l.item, (a + (r.next() * (b - a + 1) as f32) as u32).min(b))
    };
    let mut out = vec![take(&COMMON, r)];
    if r.next() < RARE_CHANCE {
        out.push(take(&RARE, r));
    }
    out
}

/// Непрочитанная записка, а если все прочитаны — любая.
fn choose_note(read: &HashSet<u8>, r: &mut Rng) -> u8 {
    let fresh: Vec<u8> = (0..NOTES.len() as u8).filter(|n| !read.contains(n)).collect();
    if fresh.is_empty() { (r.next() * NOTES.len() as f32) as u8 % NOTES.len() as u8 } else { fresh[(r.next() * fresh.len() as f32) as usize % fresh.len()] }
}

#[allow(clippy::too_many_arguments)]
pub fn act(
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<Interact>,
    inv: Res<Inventory>,
    meshes: Res<CrateMeshes>,
    mut crates: Query<(&mut Crate, &mut Mesh3d, &Transform)>,
    terminals: Query<&Terminal>,
    (mut dice, mut changes, mut note): (ResMut<Dice>, ResMut<Changes>, ResMut<NoteUi>),
    (mut gain, mut drop): (MessageWriter<Gain>, MessageWriter<DropItem>),
    mut notice: ResMut<Notice>,
) {
    if !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    let Some(target) = interact.target else { return };
    if let Ok((mut c, mut mesh, tf)) = crates.get_mut(target) {
        if c.opened || !changes.crates.insert(c.id) {
            return;
        }
        c.opened = true;
        mesh.0 = meshes.open.clone();
        let mut sim = copy(&inv);
        for (item, n) in roll(&mut dice.0) {
            give(&mut sim, &mut gain, &mut drop, item, n, tf.translation + Vec3::Y * 0.5);
        }
        if dice.0.next() < CRATE_NOTE_CHANCE {
            let n = choose_note(&changes.notes, &mut dice.0);
            changes.notes.insert(n);
            note.show(n);
            notice.0 = Some("В ящике была записка".into());
        }
    } else if let Ok(t) = terminals.get(target) {
        // У терминала всегда одна и та же запись.
        let n = (t.0 % NOTES.len() as u32) as u8;
        changes.notes.insert(n);
        note.show(n);
    }
}

// ---------- окно записки ----------

#[derive(Component)]
pub struct NotePanel;
#[derive(Component)]
pub struct NoteText;

#[derive(Resource, Default)]
pub struct NoteUi {
    open: Option<u8>,
    /// Клавиши, которыми открыли или закрыли: до отпускания игра их не видит.
    swallow: HashSet<KeyCode>,
}

impl NoteUi {
    /// Какая записка открыта.
    pub fn shown(&self) -> Option<u8> {
        self.open
    }

    pub fn show(&mut self, n: u8) {
        self.open = Some(n);
        self.swallow.insert(KeyCode::KeyE);
    }
}

/// Пока записка открыта, игра не видит ни клавиш, ни мыши (как у карты).
#[allow(clippy::too_many_arguments)]
pub fn gate(
    mut events: MessageReader<KeyboardInput>,
    mut ui: ResMut<NoteUi>,
    screen: Res<crate::menu::Screen>,
    death: Res<crate::death_system::DeathState>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut motion: ResMut<AccumulatedMouseMotion>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
) {
    if ui.open.is_none() && ui.swallow.is_empty() {
        events.clear();
        return;
    }
    let was = ui.open.is_some();
    for e in events.read() {
        if e.state == bevy::input::ButtonState::Released {
            ui.swallow.remove(&e.key_code);
        } else if was && !e.repeat && !ui.swallow.contains(&e.key_code) && matches!(e.key_code, KeyCode::KeyE | KeyCode::Escape) {
            ui.open = None;
            ui.swallow.insert(e.key_code);
        }
    }
    if *screen != crate::menu::Screen::Playing || !death.alive() {
        ui.open = None;
    }
    if was {
        keys.reset_all();
        mouse.reset_all();
        motion.delta = Vec2::ZERO;
        scroll.delta = Vec2::ZERO;
    }
    for k in &ui.swallow {
        keys.reset(*k);
    }
}

pub fn draw_note(ui: Res<NoteUi>, mut panel: Query<&mut Visibility, With<NotePanel>>, mut text: Query<&mut Text, With<NoteText>>) {
    if !ui.is_changed() {
        return;
    }
    for mut v in &mut panel {
        // Знаки на плитах показывает `rune_ui`.
        v.set_if_neq(if ui.open.is_some_and(|n| !crate::structures::rune_ui::carved(n)) { Visibility::Visible } else { Visibility::Hidden });
    }
    if let (Some(n), Ok(mut t)) = (ui.open, text.single_mut()) {
        t.0 = note_text(n).unwrap_or_default().into();
    }
}

/// Место на этом рельефе.
pub fn make(id: u32, pos: Vec3) -> Site {
    Site { id, pos, layout: layout((terrain::world_seed() as u64) << 20 | id as u64, pos, terrain::surface_y), entity: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loot_matches_weights() {
        let mut r = rng(&[8]);
        for table in [&COMMON[..], &RARE[..]] {
            let total: f32 = table.iter().map(|l| l.weight).sum();
            let n = 40_000;
            let mut got = vec![0; table.len()];
            for _ in 0..n {
                let l = pick(table, &mut r);
                got[table.iter().position(|t| t.item == l.item).unwrap()] += 1;
            }
            for (l, g) in table.iter().zip(got) {
                assert!((g as f32 / n as f32 - l.weight / total).abs() < 0.015, "{:?}", l.item);
            }
        }
        let mut rare = 0;
        for _ in 0..20_000 {
            let v = roll(&mut r);
            assert!(COMMON.iter().any(|l| l.item == v[0].0 && (l.count.0..=l.count.1).contains(&v[0].1)));
            rare += v.len() - 1;
        }
        assert!((rare as f32 / 20_000.0 - RARE_CHANCE).abs() < 0.02);
    }

    #[test]
    fn layout_is_stable_and_in_bounds() {
        for seed in 0..200 {
            let a = layout(seed, Vec3::new(10.0, 5.0, 10.0), |_, _| 5.0);
            let b = layout(seed, Vec3::new(10.0, 5.0, 10.0), |_, _| 5.0);
            assert_eq!(a.debris, b.debris);
            assert!((3..=8).contains(&a.debris.len()) && (1..=3).contains(&a.crates.len()));
            assert!(a.debris.iter().map(|d| d.1).chain(a.crates.iter().map(|c| c.0)).all(|p| p.distance(Vec3::new(10.0, 5.0, 10.0)) <= WRECK_RADIUS));
            assert!(!site_geo(&Site { id: seed as u32, pos: Vec3::ZERO, layout: a, entity: None }).is_empty());
        }
    }

    #[test]
    fn fresh_notes_first() {
        let mut r = rng(&[1]);
        let read: HashSet<u8> = (0..5).collect();
        assert_eq!(choose_note(&read, &mut r), 5);
        let all: HashSet<u8> = (0..6).collect();
        assert!(choose_note(&all, &mut r) < 6);
    }
}
