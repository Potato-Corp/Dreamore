//! /locate biome <имя> | /locate structure <имя>: ищет ближайший биом или постройку,
//! ставит метку на карту (одна, новая заменяет старую) и показывает стрелку вверху кадра,
//! как к лифту в шахте. Дошёл (ближе `REACHED` м) — стрелка пропадает, метка остаётся.
//! Только с читами (`commands::COMMANDS`), слово biome или structure обязательно.

use crate::camp::{layout, mine};
use crate::map::data::Layer;
use crate::map::waypoints::{IconId, Kind, Waypoint, Waypoints};
use crate::player::PlayerCamera;
use crate::world::terrain::{self, Biome};
use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

pub const BIOMES: &[&str] = &["palm_island", "amber_forest", "dunes", "sulfur_caves"];
pub const STRUCTURES: &[&str] = &[
    "base_camp",
    "mine",
    "pier",
    "sea_caves",
    "old_well",
    "abandoned_mine",
    "abandoned_camp",
    "observation_tower",
    "abandoned_cabin",
    "old_bridge",
    "mining_storage",
    "velora_center",
    "velora_hq",
    "sunken_ruins",
    "trading_boat",
    "underground_fortress",
    "king_tree",
];

/// Ближе стольких метров по горизонтали — пришёл.
const REACHED: f32 = 8.0;
/// Где висит стрелка (как у стрелки к лифту, `camp::guide`).
const PLACE: Vec3 = Vec3::new(0.0, 0.40, -1.0);
const TURN: f32 = 7.0;
const COLOR: [u8; 3] = [255, 159, 10];

/// Куда ведёт стрелка.
#[derive(Resource, Default)]
pub struct LocateTarget {
    pub pos: Option<Vec3>,
    /// Что ищем: биом считается найденным, как только игрок в нём (хоть и над ним в полёте).
    name: String,
    dir: Vec2,
    pitch: f32,
}

impl LocateTarget {
    pub fn active(&self) -> bool {
        self.pos.is_some()
    }

    /// Повести стрелкой и меткой на карте к точке (как /locate), например к люку сектора.
    pub fn guide(&mut self, points: &mut Waypoints, name: &str, pos: Vec3) {
        set_mark(points, name, pos);
        self.pos = Some(pos);
        self.name = name.to_string();
        self.dir = Vec2::ZERO;
    }
}

#[derive(Component)]
struct LocateArrow;

pub struct LocatePlugin;

impl Plugin for LocatePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LocateTarget>().add_systems(Update, (attach, command, point).chain());
    }
}

/// Понятное имя для ответа и метки.
pub fn title(name: &str) -> &'static str {
    match name {
        "palm_island" => "Пальмовый остров",
        "amber_forest" => "Янтарный Лес",
        "dunes" => "Дюны",
        "sulfur_caves" => "Серные Пещеры",
        "base_camp" => "Base_camp",
        "mine" => "Шахта",
        "pier" => "Пирс",
        "sea_caves" => "Подводные Тоннели",
        _ => crate::structures::sites::Kind::from_id(name).map_or("?", |k| k.title()),
    }
}

/// Подходит ли точка поверхности для биома (с запасом от кромки, чтобы метка была внутри).
fn fits(name: &str, x: f32, z: f32) -> bool {
    let land = || terrain::surface_y(x, z) > crate::water::WATER_Y + 0.5;
    match name {
        "palm_island" => terrain::biome_at(x, z) == Biome::Dream && land() && terrain::amber_weight(x, z) <= 0.0,
        "amber_forest" => terrain::amber_weight(x, z) > 0.8 && land(),
        "dunes" => crate::dunes::zone::depth(x, z) > 60.0 && terrain::mountain_weight(x, z) <= 0.0,
        _ => false,
    }
}

/// Игрок уже в искомом биоме (на земле или в полёте над ним).
fn inside(name: &str, eye: Vec3) -> bool {
    let (x, z) = (eye.x, eye.z);
    let surface = eye.y > crate::camp::mine::MINE_TOP;
    match name {
        "amber_forest" => surface && terrain::amber_weight(x, z) > 0.5,
        "dunes" => surface && terrain::dune_weight(x, z) > 0.5,
        "palm_island" => surface && terrain::biome_at(x, z) == Biome::Dream && terrain::surface_y(x, z) > crate::water::WATER_Y + 0.5,
        "sulfur_caves" => !surface && mine::in_sulfur(eye),
        _ => false,
    }
}

/// Ближайшая подходящая точка поверхности: кольца от `from` через 24 м.
fn search_surface(name: &str, from: Vec2) -> Option<Vec2> {
    if fits(name, from.x, from.y) {
        return Some(from);
    }
    let half = crate::world::world_half_size();
    let mut r = 24.0;
    while r < half * 1.5 {
        let n = ((std::f32::consts::TAU * r / 24.0).ceil() as usize).max(8);
        let mut best: Option<Vec2> = None;
        for i in 0..n {
            let p = from + Vec2::from_angle(i as f32 / n as f32 * std::f32::consts::TAU) * r;
            if p.x.abs().max(p.y.abs()) < half - 20.0 && fits(name, p.x, p.y) && best.is_none_or(|b| b.distance_squared(from) > p.distance_squared(from)) {
                best = Some(p);
            }
        }
        if best.is_some() {
            return best;
        }
        r += 24.0;
    }
    None
}

fn on_ground(p: Vec2) -> Vec3 {
    Vec3::new(p.x, terrain::surface_y(p.x, p.y).max(crate::water::WATER_Y), p.y)
}

/// Где находится биом или постройка, ближайшее к `from`.
#[cfg(test)]
pub fn find(kind: &str, name: &str, from: Vec3) -> Result<Vec3, String> {
    find_variant(kind, name, None, from)
}

/// Как `find`, с вариантом постройки (`/locate structure abandoned_mine 2`).
pub fn find_variant(kind: &str, name: &str, variant: Option<u8>, from: Vec3) -> Result<Vec3, String> {
    let known = match kind {
        "biome" => BIOMES,
        "structure" => STRUCTURES,
        _ => return Err("Пример: /locate biome amber_forest или /locate structure base_camp".into()),
    };
    if !known.contains(&name) {
        return Err(format!("Нет такого: {name}. Можно: {}", known.join(", ")));
    }
    match name {
        "base_camp" => Ok(on_ground(layout::GAZEBO)),
        "mine" => Ok(on_ground(layout::MINE)),
        "pier" => layout::get().pier.map(|(_, end)| on_ground(end)).ok_or_else(|| "В этом мире пирса нет".into()),
        "sea_caves" => crate::seacave::caves()
            .iter()
            .flat_map(|c| c.entrances.iter().copied())
            .min_by(|a, b| a.distance_squared(from).total_cmp(&b.distance_squared(from)))
            .ok_or_else(|| "Подводных Тоннелей в этом мире нет".into()),
        "sulfur_caves" => mine::zones()
            .into_iter()
            .map(|z| z.center + Vec3::Y * 0.5)
            .min_by(|a, b| a.distance_squared(from).total_cmp(&b.distance_squared(from)))
            .ok_or_else(|| "Серных Пещер в шахте этого мира нет".into()),
        _ => match crate::structures::locate_variant(name, variant, from.xz()) {
            Some(r) => r,
            None => search_surface(name, from.xz()).map(on_ground).ok_or_else(|| format!("{} не найден", title(name))),
        },
    }
}

/// Одна метка поиска: новая заменяет старую.
fn set_mark(points: &mut Waypoints, name: &str, pos: Vec3) {
    points.0.retain(|w| w.kind != Kind::Locate);
    let id = points.0.iter().map(|w| w.id).max().unwrap_or(0) + 1;
    points.0.push(Waypoint {
        id,
        name: title(name).into(),
        pos,
        layer: Layer::at(pos),
        color: COLOR,
        icon: IconId::Flag,
        visible: true,
        kind: Kind::Locate,
    });
}

fn attach(
    mut commands: Commands,
    lib: Res<crate::viewmodel::AnimLibrary>,
    cams: Query<Entity, Added<PlayerCamera>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let layer = if lib.common.own_camera { crate::viewmodel::VIEWMODEL_LAYER } else { crate::water::WATER_LAYER };
    for cam in &cams {
        commands.entity(cam).with_child((
            LocateArrow,
            Mesh3d(meshes.add(crate::camp::guide::arrow_mesh())),
            MeshMaterial3d(mats.add(StandardMaterial { unlit: true, fog_enabled: false, cull_mode: None, ..default() })),
            Transform::from_translation(PLACE).with_scale(Vec3::splat(0.12)),
            RenderLayers::layer(layer),
            NotShadowCaster,
            NoFrustumCulling,
            Visibility::Hidden,
        ));
    }
}

fn command(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut target: ResMut<LocateTarget>,
    mut points: ResMut<Waypoints>,
    mut notice: ResMut<crate::inventory::Notice>,
    mut chat: ResMut<crate::chat::ChatState>,
    time: Res<Time>,
) {
    for c in cmds.read() {
        let words: Vec<String> = c.0.split_whitespace().map(str::to_lowercase).collect();
        if words.first().map(String::as_str) != Some("locate") {
            continue;
        }
        let from = camera.single().map(|t| t.translation()).unwrap_or(Vec3::ZERO);
        let (kind, name, variant) = match words.as_slice() {
            // Слово biome или structure обязательно.
            [_, k, n] => (k.as_str(), n.as_str(), None),
            [_, k, n, v] => match v.parse::<u8>() {
                Ok(v) if v >= 1 => (k.as_str(), n.as_str(), Some(v)),
                _ => ("", "", None),
            },
            _ => ("", "", None),
        };
        // Ответ и в чат: следом можно написать /tp без координат.
        let line = match find_variant(kind, name, variant, from) {
            Ok(pos) => {
                set_mark(&mut points, name, pos);
                target.pos = Some(pos);
                target.name = name.to_string();
                target.dir = Vec2::ZERO;
                let d = pos.xz().distance(from.xz());
                let floor = match Layer::at(pos) {
                    Layer::Mine(f) => format!(", этаж шахты {}", f + 1),
                    Layer::Surface => String::new(),
                };
                format!("{}: {:.0} {:.0} {:.0}, {d:.0} м{floor}. Метка на карте, /tp - телепорт", title(name), pos.x, pos.y, pos.z)
            }
            Err(e) => e,
        };
        chat.reply(line.clone(), time.elapsed_secs());
        notice.0 = Some(line);
    }
}

#[allow(clippy::too_many_arguments)]
fn point(
    time: Res<Time>,
    screen: Res<crate::menu::Screen>,
    death: Res<crate::death_system::DeathState>,
    mut points: ResMut<Waypoints>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut target: ResMut<LocateTarget>,
    mut arrows: Query<(&mut Transform, &mut Visibility), With<LocateArrow>>,
    mut notice: ResMut<crate::inventory::Notice>,
) {
    let (Ok(cam), Ok((mut tf, mut vis))) = (camera.single(), arrows.single_mut()) else {
        return;
    };
    // Метку удалили на карте или начался новый мир — стрелка тоже пропадает.
    if target.pos.is_some() && !points.0.iter().any(|w| w.kind == Kind::Locate) {
        target.pos = None;
    }
    let eye = cam.translation();
    let Some(to) = target.pos else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    if inside(&target.name, eye) || (to.xz().distance(eye.xz()) < REACHED && Layer::at(to) == Layer::at(eye)) {
        target.pos = None;
        // Цель достигнута: метка (и её луч) тоже убирается.
        points.0.retain(|w| w.kind != Kind::Locate);
        notice.0 = Some("Ты на месте".into());
        vis.set_if_neq(Visibility::Hidden);
        return;
    }
    let show = *screen == crate::menu::Screen::Playing && death.alive();
    vis.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
    if !show {
        return;
    }
    let want = (to.xz() - eye.xz()).normalize_or(Vec2::NEG_Y);
    let dt = time.delta_secs();
    let k = 1.0 - (-TURN * dt).exp();
    target.dir = if target.dir == Vec2::ZERO {
        want
    } else {
        let a = target.dir.angle_to(want) * k;
        Vec2::from_angle(a).rotate(target.dir).normalize_or(want)
    };
    // Цель выше или ниже (гора, этаж шахты) — стрелка наклоняется вверх или вниз.
    let want_pitch = crate::camp::guide::arrow_pitch(to.y + 1.0 - eye.y, to.xz().distance(eye.xz()));
    target.pitch += (want_pitch - target.pitch) * k;
    let t = time.elapsed_secs();
    tf.translation = PLACE + Vec3::Y * (t * 2.4).sin() * 0.012;
    tf.rotation = crate::camp::guide::arrow_rotation(cam, target.dir, target.pitch);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_biomes_and_structures() {
        let _seed = terrain::lock_seed(12345);
        let p = find("biome", "amber_forest", Vec3::ZERO).unwrap();
        assert!(terrain::amber_weight(p.x, p.z) > 0.8);
        // Находится у начала леса этого мира, а не где-то в глубине.
        assert!(p.xz().length() < (terrain::amber_from() + 200.0) * 1.5, "{p}");
        let d = find("biome", "dunes", Vec3::ZERO).unwrap();
        assert_eq!(terrain::biome_at(d.x, d.z), Biome::Dunes);
        // Стоишь на острове — он и находится.
        let i = find("biome", "palm_island", Vec3::new(0.0, 20.0, 0.0)).unwrap();
        assert!(i.xz().length() < 30.0);
        assert!(find("structure", "base_camp", Vec3::ZERO).is_ok());
        let s = find("structure", "sea_caves", Vec3::ZERO).unwrap();
        assert!(crate::seacave::caves().iter().any(|c| c.entrances.contains(&s)));
        assert!(find("biome", "nowhere", Vec3::ZERO).is_err());
        assert!(find("thing", "camp", Vec3::ZERO).is_err());
    }
}
