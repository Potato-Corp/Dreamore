//! Стартовый лагерь (ROADMAP 5): есть в каждом мире у точки появления.
//! Беседка — безопасная зона со скамейкой, столом, сундуками, печью и верстаком.
//! Тропинка ведёт к стогам сена (верстак, сундук, фонарь) и к вышке со старым лифтом
//! вниз, в шахту (`mine`, `underground`). Где что стоит — `layout`.

pub mod gems;
pub mod guide;
pub mod layout;
pub mod lift_panel;
pub mod mine;
pub mod mine_gen;
pub mod mine_far;
pub mod mine_fx;
pub mod models;
pub mod oldlift;
pub mod oldmine;
pub mod ore;
pub mod smooth;
pub mod sulfur;
pub mod underground;

use crate::craft::SpawnPlaced;
use crate::drops::{Aiming, Interact, ray_hit};
use crate::inventory::{Item, Stack};
use crate::nature::Obstacles;
use crate::player::{Player, PlayerCamera, ViewKick};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use layout::{GAZEBO, GAZEBO_HALF, MINE};
use models::VOX;

/// Всё, что построил лагерь (убирается при пересоздании мира).
#[derive(Component)]
pub struct CampPiece;

/// Выдать стартовые вещи лагеря: верстак, печь, сундуки с едой (новый мир или старое сохранение).
#[derive(Message, Clone, Copy, Debug)]
pub struct CampKit;

/// Клетка лифта: ездит по стволу от `top` (у земли) до нижнего этажа шахты.
#[derive(Component)]
pub struct Cage {
    pub top: Vec3,
}

/// Остановок у лифта: поверхность и этажи шахты.
const STOPS: usize = mine::LIFT_FLOORS + 1;

impl Cage {
    /// Высота пола клетки на остановке (0 — поверхность, дальше этажи).
    fn stop_y(&self, stop: usize) -> f32 {
        if stop == 0 { self.top.y } else { mine::level_y(stop - 1) + 0.02 }
    }
}

/// Половинка люка над стволом в зале этажа: разъезжается, когда проходит клетка.
#[derive(Component)]
struct Hatch {
    floor: f32,
    side: f32,
}

/// Две половинки люка на полу `floor`.
fn spawn_hatch(commands: &mut Commands, meshes: &mut Assets<Mesh>, wood: &Handle<crate::structures::StructureMat>, root: Entity, floor: f32) {
    let mesh = meshes.add(models::hatch());
    for side in [-1.0, 1.0] {
        commands.spawn((
            Hatch { floor, side },
            Mesh3d(mesh.clone()),
            MeshMaterial3d(wood.clone()),
            Transform::from_xyz(MINE.x, floor, MINE.y),
            ChildOf(root),
        ));
    }
}

/// Насколько люк открыт: 1 — клетка проходит, 0 — далеко.
fn hatch_open(floor: f32, cage: f32) -> f32 {
    // Клетка занимает место от своего пола до верхней рамы.
    let gap = (cage - floor).max(floor - (cage + CAGE_FRAME + 0.2)).max(0.0);
    ease(1.0 - (gap - 0.1) / 1.2)
}

fn hatches(cages: Query<&Transform, (With<Cage>, Without<Hatch>)>, mut q: Query<(&Hatch, &mut Transform)>) {
    let Ok(cage) = cages.single() else {
        return;
    };
    for (h, mut tf) in &mut q {
        let open = hatch_open(h.floor, cage.translation.y);
        // Сначала опускается под настил, потом разъезжается.
        let (down, out) = ((open * 4.0).min(1.0), ((open - 0.25) / 0.75).max(0.0));
        let x = MINE.x + h.side * layout::SHAFT_HALF * (0.5 + out);
        let at = Vec3::new(x, h.floor - 0.1 - 0.14 * down, MINE.y);
        if tf.translation != at {
            tf.translation = at;
        }
    }
}

/// Трос лифта: от низа колеса на вышке до верхней рамы клетки, тянется за клеткой.
#[derive(Component)]
struct Rope {
    /// Верх троса (низ колеса), мировая высота.
    top: f32,
}

/// Верхняя рама клетки над её полом, м.
const CAGE_FRAME: f32 = 20.0 * VOX;

/// Светящееся ядро фонаря и его свет: чуть мерцают.
#[derive(Component)]
struct Flicker {
    phase: f32,
    power: f32,
}

/// Стог сена: коса срезает его по кусочку, за удар — пшеница.
#[derive(Component)]
pub struct Haystack {
    pub k: u8,
    hp: u32,
    obstacle: u32,
}

/// Сколько ударов косой выдерживает стог.
const HAY_HP: u32 = 8;

/// Фонарь под крышей беседки: его можно снять (E). В сохранении — `haygone` с номером `LAMP_GONE`.
#[derive(Component)]
pub struct CampLamp;
pub const LAMP_GONE: u8 = 10;
/// Длина цепочки фонаря беседки в кубиках: сам фонарь висит над столом.
const LAMP_CHAIN: i32 = 20;
/// Подъём конька крыши над карнизом, м.
const ROOF_RISE: f32 = 2.5;

/// Свес крыши беседки за край пола, м.
pub const ROOF_OVERHANG: f32 = 0.8;

/// Изнанка крыши беседки над точкой (сдвиг от середины), высота над площадкой лагеря.
pub fn roof_height(off: Vec2) -> f32 {
    let half = GAZEBO_HALF + ROOF_OVERHANG;
    let eave = DECK + (models::GAZEBO_POSTS + 1) as f32 * VOX;
    eave + ROOF_RISE * (1.0 - off.abs().max_element() / half).max(0.0) - 0.16
}

/// Толщина крыши беседки для столкновений, м.
const ROOF_THICK: f32 = 0.35;
/// Колец крыши в столкновениях: каждое выше прошлого на ROOF_RISE/ROOF_RINGS (меньше ступеньки).
const ROOF_RINGS: usize = 12;

/// Крыша беседки для столкновений (`structures::collide`): кольца-рамки по скату, от карниза к коньку.
/// Изнутри держат голову, снаружи на них можно стоять и подниматься по скату.
pub fn roof_boxes() -> Vec<(Vec3, Vec3)> {
    let level = layout::get().level;
    let half = GAZEBO_HALF + ROOF_OVERHANG;
    let mut out = Vec::with_capacity(ROOF_RINGS * 4);
    for i in 0..ROOF_RINGS {
        let (outer, inner) = (half * (1.0 - i as f32 / ROOF_RINGS as f32), half * (1.0 - (i + 1) as f32 / ROOF_RINGS as f32));
        // Низ кольца — изнанка у его внутреннего края (выше), верх — над наружным краем.
        let low = level + roof_height(Vec2::new(inner, 0.0));
        let (y0, y1) = (low, low + ROOF_THICK);
        let c = GAZEBO;
        let b = |x0: f32, z0: f32, x1: f32, z1: f32| (Vec3::new(c.x + x0, y0, c.y + z0), Vec3::new(c.x + x1, y1, c.y + z1));
        if i + 1 == ROOF_RINGS {
            out.push(b(-outer, -outer, outer, outer));
            break;
        }
        out.push(b(-outer, -outer, outer, -inner));
        out.push(b(-outer, inner, outer, outer));
        out.push(b(-outer, -inner, -inner, inner));
        out.push(b(inner, -inner, outer, inner));
    }
    out
}

/// Потолок беседки над точкой мира (`None` — не в беседке).
pub fn gazebo_ceiling(p: Vec3) -> Option<f32> {
    let off = p.xz() - GAZEBO;
    (off.abs().max_element() < GAZEBO_HALF && p.y > mine::MINE_TOP).then(|| layout::get().level + roof_height(off))
}

/// Стол и пуфик беседки: середина, радиус, высота в кубиках над полом.
const TABLE: (Vec2, f32) = (Vec2::new(0.0, 0.3), 8.6 * VOX);
const POUF: (Vec2, f32) = (Vec2::new(-1.9, 0.3), 3.9 * VOX);
const TABLE_CELLS: f32 = 4.0;

fn table_top() -> f32 {
    layout::get().level + layout::DECK + TABLE_CELLS * VOX
}

/// Верх стола или пуфика беседки под точкой.
pub fn table_under(p: Vec3) -> Option<f32> {
    if p.y < mine::MINE_TOP {
        return None;
    }
    [TABLE, POUF].iter().any(|(at, r)| p.xz().distance(GAZEBO + *at) < *r).then(table_top)
}

/// Куда сдвинуть постройку радиуса `r`, чтобы она не торчала из края стола: середина над столом — внутрь,
/// рядом — наружу. Верх стола, если она стоит на нём.
pub fn table_fit(p: Vec3, r: f32) -> (Vec3, Option<f32>) {
    if p.y < mine::MINE_TOP {
        return (p, None);
    }
    for (at, tr) in [TABLE, POUF] {
        let c = GAZEBO + at;
        let d = p.xz() - c;
        let (len, dir) = (d.length(), d.normalize_or(Vec2::X));
        if len < tr {
            let q = c + dir * len.min((tr - r * 0.75).max(0.0));
            return (Vec3::new(q.x, p.y, q.y), Some(table_top()));
        }
        if len < tr + r * 0.75 {
            let q = c + dir * (tr + r * 0.75);
            return (Vec3::new(q.x, p.y, q.y), None);
        }
    }
    (p, None)
}

/// Точка внутри пола беседки (для постройки мебели на нём).
pub fn in_gazebo_deck(p: Vec3) -> bool {
    let level = layout::get().level;
    (p.xz() - GAZEBO).abs().max_element() < GAZEBO_HALF && p.y < level + layout::DECK && p.y > level - 0.6
}

/// E по фонарю беседки — снять его.
fn take_lamp(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<Interact>,
    lamps: Query<(Entity, &Transform), With<CampLamp>>,
    mut gain: MessageWriter<crate::inventory::Gain>,
) {
    for (e, tf) in &lamps {
        if keys.just_pressed(KeyCode::KeyE) && interact.target == Some(e) {
            gain.write(crate::inventory::Gain { item: Item::Lamp, count: 1, at: tf.translation - Vec3::Y * LAMP_CHAIN as f32 * VOX, wear: 0, mods: None });
            commands.entity(e).despawn();
        }
    }
}

fn aim_lamp(camera: Query<&GlobalTransform, With<crate::player::PlayerCamera>>, lamps: Query<(Entity, &Transform), With<CampLamp>>, mut interact: ResMut<Interact>) {
    let Ok(cam) = camera.single() else { return };
    for (e, tf) in &lamps {
        // Фонарь висит высоко: дотянуться можно чуть дальше обычного.
        let at = tf.translation - Vec3::Y * (LAMP_CHAIN as f32 + 2.5) * VOX;
        let to = at - cam.translation();
        let t = to.dot(cam.forward().as_vec3());
        if t > 0.0 && t < 4.5 && (to - cam.forward().as_vec3() * t).length() < 0.4 {
            interact.offer(e, t, "[E] Снять фонарь".into());
        }
    }
}

/// Убрать скошенные стога (из сохранения).
pub fn remove_haystacks(world: &mut World, gone: &[u8]) {
    let list: Vec<(Entity, u32, Vec2)> = world
        .query::<(Entity, &Haystack, &Transform)>()
        .iter(world)
        .filter(|(_, h, _)| gone.contains(&h.k))
        .map(|(e, h, tf)| (e, h.obstacle, tf.translation.xz()))
        .collect();
    for (e, id, at) in list {
        world.resource_mut::<Obstacles>().remove(id, at);
        world.despawn(e);
    }
    if gone.contains(&LAMP_GONE) {
        let lamps: Vec<Entity> = world.query_filtered::<Entity, With<CampLamp>>().iter(world).collect();
        for e in lamps {
            world.despawn(e);
        }
    }
}

/// Безопасная зона: злые мобы сюда не заходят (мобов ещё нет — им проверять `is_safe`).
#[allow(dead_code)]
pub fn is_safe(p: Vec3) -> bool {
    let d = (p.xz() - GAZEBO).abs();
    d.x.max(d.y) < GAZEBO_HALF + 0.4 && p.y > mine::MINE_TOP
}

/// Где появляется игрок в новом мире: в беседке у прохода к шахте, лицом к тропинке.
pub fn spawn_point() -> Vec2 {
    GAZEBO + Vec2::new(0.0, -2.2)
}

use layout::DECK;
/// Скорость клетки посередине пути, м/с.
const LIFT_SPEED: f32 = 6.0;

/// Лифт: где клетка и едет ли она (с игроком или пустая по вызову).
#[derive(Resource, Default)]
pub struct Ride {
    pub active: bool,
    /// Остановка, где клетка стоит или куда едет (0 — поверхность).
    pub stop: usize,
    t: f32,
    secs: f32,
    from: f32,
    to: f32,
    /// Игрок едет внутри (ходит по клетке, но не прыгает).
    carry: bool,
}

impl Ride {
    fn start(&mut self, cage: &Cage, y: f32, stop: usize, carry: bool) {
        let to = cage.stop_y(stop);
        *self = Ride { active: true, stop, t: 0.0, secs: (to - y).abs() / LIFT_SPEED + 1.5, from: y, to, carry };
    }
}

pub struct CampPlugin;

impl Plugin for CampPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<CampKit>()
            .init_resource::<Ride>()
            .add_systems(
                Startup,
                (build_camp, underground::build).chain().after(crate::nature::spawn_nature),
            )
            .add_systems(
                Update,
                (
                    (lift_aim, aim_lamp).in_set(Aiming),
                    take_lamp.run_if(crate::menu::playing).run_if(crate::chat::chat_closed).run_if(crate::inventory::inventory_closed).after(Aiming),
                    (lift_use.after(Aiming), ride.before(crate::player::PlayerSystems::Move), ropes, hatches).chain().run_if(crate::menu::playing),
                    give_kit,
                    mow_hay.run_if(crate::menu::playing),
                    flicker,
                    kit_cmd,
                    lift_cmd.run_if(crate::menu::playing),
                ),
            )
            .add_plugins((underground::UndergroundPlugin, guide::GuidePlugin, lift_panel::LiftPanelPlugin, oldmine::OldMinePlugin, oldlift::OldLiftPlugin));
    }
}

/// Материалы построек: дерево (цвет из вершин) и светящиеся ядра фонарей.
pub fn camp_materials(materials: &mut Assets<StandardMaterial>) -> (Handle<StandardMaterial>, Handle<StandardMaterial>) {
    let wood = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.92,
        reflectance: 0.1,
        ..default()
    });
    let glow = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        emissive: LinearRgba::rgb(3.0, 1.9, 0.7),
        unlit: true,
        ..default()
    });
    (wood, glow)
}

/// Повернуть точку `p` вокруг нуля на `yaw`.
fn rot(p: Vec2, yaw: f32) -> Vec2 {
    Vec2::from_angle(-yaw).rotate(p)
}

/// Строит неподвижные постройки лагеря: беседку, стога, фонари, вышку с лифтом.
pub fn build_camp(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut obstacles: ResMut<Obstacles>,
    mut smats: ResMut<Assets<crate::structures::StructureMat>>,
) {
    let l = layout::get();
    let y = l.level;
    let (wood, glow) = camp_materials(&mut materials);
    // Гладкие постройки (этап B правок 2026-12-10): узор материала из шейдера построек.
    let smat = crate::structures::new_material(&mut smats);
    let spawn_s = |commands: &mut Commands, meshes: &mut Assets<Mesh>, mesh: Mesh, pos: Vec3, yaw: f32| {
        commands
            .spawn((
                CampPiece,
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(smat.clone()),
                Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(yaw)),
            ))
            .id()
    };
    let at = |p: Vec2, dy: f32| Vec3::new(p.x, y + dy, p.y);
    let spawn = |commands: &mut Commands, meshes: &mut Assets<Mesh>, mesh: Mesh, pos: Vec3, yaw: f32| {
        commands
            .spawn((
                CampPiece,
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(wood.clone()),
                Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(yaw)),
            ))
            .id()
    };

    // Беседка: пол чуть выше площадки, сквозь столбы не пройти. Внутри стол и стул.
    spawn_s(&mut commands, &mut meshes, models::gazebo(&l.doors), at(GAZEBO, DECK - VOX), 0.0);
    // Крыша из соломы: гладкие скаты с текстурой и бахрома по краю.
    let eave = DECK + (models::GAZEBO_POSTS + 1) as f32 * VOX;
    let (roof, fringe) = models::thatch_roof(GAZEBO_HALF + 0.8, eave, ROOF_RISE);
    let roof_mat = materials.add(StandardMaterial {
        base_color: Color::linear_rgb(1.25, 1.2, 1.1),
        base_color_texture: Some(images.add(models::thatch_texture(false))),
        perceptual_roughness: 1.0,
        reflectance: 0.05,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    let fringe_mat = materials.add(StandardMaterial {
        base_color: Color::linear_rgb(1.25, 1.2, 1.1),
        base_color_texture: Some(images.add(models::thatch_texture(true))),
        alpha_mode: AlphaMode::Mask(0.5),
        perceptual_roughness: 1.0,
        reflectance: 0.05,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    for (mesh, mat) in [(roof, roof_mat), (fringe, fringe_mat)] {
        commands.spawn((
            CampPiece,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(mat),
            Transform::from_xyz(GAZEBO.x, l.level, GAZEBO.y),
        ));
    }
    let p = GAZEBO_HALF - 2.0 * VOX;
    for (x, z) in [(-p, -p), (p, -p), (-p, p), (p, p), (0.0, -p), (0.0, p), (-p, 0.0), (p, 0.0)] {
        obstacles.add_circle(GAZEBO + Vec2::new(x, z), 0.25);
    }
    // Внутри круглый плоский стол без ножек и пуфик (просьба пользователя 2026-11-25).
    let table = GAZEBO + TABLE.0;
    spawn(&mut commands, &mut meshes, models::modern_table(), at(table, DECK), 0.0);
    // Верх столешницы и сиденья: на них можно встать и положить предмет.
    let top = |cells: f32| at(table, DECK).y + cells * VOX;
    obstacles.add_furniture(table, TABLE.1, mine::MINE_TOP, top(TABLE_CELLS));
    let chair = GAZEBO + POUF.0;
    spawn(&mut commands, &mut meshes, models::chair(), at(chair, DECK), 0.0);
    obstacles.add_furniture(chair, POUF.1, mine::MINE_TOP, top(TABLE_CELLS));
    // Фонарь под крышей.
    let (body, core, light) = models::lantern_hanging(LAMP_CHAIN);
    let lamp = lantern(&mut commands, &mut meshes, &smat, &glow, body, core, at(GAZEBO, roof_height(Vec2::ZERO)), light);
    commands.entity(lamp).insert((CampLamp, crate::qol::lamp_swing::Swing::new((LAMP_CHAIN as f32 + 2.5) * VOX)));

    // Стоянка со стогами: два стога, фонарь на столбе (верстак и сундук ставит `give_kit`).
    for (k, off) in [Vec2::new(-1.7, 0.4), Vec2::new(1.6, 0.9)].into_iter().enumerate() {
        let p = l.hay + rot(off, l.hay_yaw);
        let id = spawn_s(&mut commands, &mut meshes, models::haystack(k as i32 + l.hay.x as i32), at(p, -0.1), l.hay_yaw + k as f32);
        // Стог купольный, ~2,75 м: широкий низ и узкая макушка, выше — воздух.
        let base = y - 0.1;
        let obstacle = obstacles.add_mound(p, &[(1.25, base + 1.5), (1.0, base + 2.2), (0.6, base + 2.75)]);
        commands.entity(id).insert(Haystack { k: k as u8, hp: HAY_HP, obstacle });
    }
    let post = l.hay + rot(Vec2::new(-0.2, 2.6), l.hay_yaw);
    let (body, core, light) = models::lantern_post();
    lantern(&mut commands, &mut meshes, &smat, &glow, body, core, at(post, 0.0).with_y(y), light);
    obstacles.add_circle(post, 0.15);

    // Пирс на ближайшем берегу: по нему ходят рыбачить, тропинки к нему нет.
    if let Some((start, dir)) = l.pier {
        let yaw = (-dir.y).atan2(dir.x);
        let mesh = models::pier();
        spawn_s(&mut commands, &mut meshes, mesh, Vec3::new(start.x, layout::PIER_Y, start.y), yaw);
        let post = start + dir * (layout::PIER_LEN - 0.6) + dir.perp() * (layout::PIER_HEAD_HALF - 0.8);
        let (body, core, light) = models::lantern_post();
        lantern(&mut commands, &mut meshes, &smat, &glow, body, core, Vec3::new(post.x, layout::PIER_Y, post.y), light);
        info!("пирс: {start:.1} -> {dir:.2}");
    }

    // Вышка лифта и клетка.
    spawn_s(&mut commands, &mut meshes, models::headframe(models::HEADFRAME, true), at(MINE, 0.0), 0.0);
    // Два троса с колеса к клетке: клетку опускают и поднимают за них.
    // Тросы — гладкие цилиндры, растягиваются по Y.
    let rope_mesh = meshes.add(Cylinder::new(0.5, 1.0).mesh().resolution(8));
    let rope_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.42, 0.36, 0.28),
        perceptual_roughness: 0.9,
        ..default()
    });
    let rope_top = y + (models::HEADFRAME + 1) as f32 * VOX;
    for x in [-1.5 * VOX, 1.5 * VOX] {
        let bottom = y + 0.04 + CAGE_FRAME;
        commands.spawn((
            CampPiece,
            Rope { top: rope_top },
            Mesh3d(rope_mesh.clone()),
            MeshMaterial3d(rope_mat.clone()),
            Transform::from_xyz(MINE.x + x, (rope_top + bottom) * 0.5, MINE.y).with_scale(Vec3::new(0.07, rope_top - bottom, 0.07)),
            NotShadowCaster,
        ));
    }
    let hf = (models::CAGE_HALF + 1) as f32 * VOX;
    for (x, z) in [(-hf, -hf), (hf, -hf), (-hf, hf), (hf, hf)] {
        obstacles.add_circle(MINE + Vec2::new(x, z), 0.18);
    }
    // Ствол: настил вокруг, обшивка до потолка шахты, клетка наверху.
    spawn_s(&mut commands, &mut meshes, models::collar(layout::SHAFT_HALF, layout::HOLE_HALF as f32 + 0.3), at(MINE, -VOX + 0.04), 0.0);
    let shaft_bottom = mine::FLOOR_Y + mine::HEIGHT - 0.25;
    spawn(&mut commands, &mut meshes, models::shaft(shaft_bottom, y + 0.02, layout::SHAFT_HALF), Vec3::new(MINE.x, 0.0, MINE.y), 0.0);
    let top = at(MINE, 0.04);
    mine::set_cage_y(top.y);
    debug!("клетка лифта {top}");
    commands.insert_resource(Ride::default());
    commands.spawn((CampPiece, Cage { top }, Mesh3d(meshes.add(models::cage())), MeshMaterial3d(smat.clone()), Transform::from_translation(top)));
}

#[allow(clippy::too_many_arguments)]
fn lantern(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    wood: &Handle<crate::structures::StructureMat>,
    glow: &Handle<StandardMaterial>,
    body: Mesh,
    core: Mesh,
    pos: Vec3,
    light: Vec3,
) -> Entity {
    commands
        .spawn((
            CampPiece,
            Mesh3d(meshes.add(body)),
            MeshMaterial3d(wood.clone()),
            Transform::from_translation(pos),
        ))
        .with_children(|c| {
            c.spawn((Mesh3d(meshes.add(core)), MeshMaterial3d(glow.clone()), NotShadowCaster));
            c.spawn((
                Flicker { phase: pos.x * 1.7 + pos.z, power: 14_000.0 },
                PointLight {
                    color: Color::srgb(1.0, 0.74, 0.40),
                    intensity: 14_000.0,
                    range: 11.0,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(light),
            ));
        })
        .id()
}

fn flicker(time: Res<Time>, mut q: Query<(&Flicker, &mut PointLight)>) {
    let t = time.elapsed_secs();
    for (f, mut l) in &mut q {
        let k = 0.9 + 0.06 * (t * 7.3 + f.phase).sin() + 0.04 * (t * 13.1 + f.phase * 2.0).sin();
        l.intensity = f.power * k;
    }
}

/// Стартовые вещи у стогов: верстак и сундук (иногда второй, пустой).
fn give_kit(mut msgs: MessageReader<CampKit>, mut spawn: MessageWriter<SpawnPlaced>) {
    if msgs.read().count() == 0 {
        return;
    }
    let l = layout::get();
    // Каждый новый мир — свои клетки (зерно мира и время), а не первые подряд.
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
    let chest = |items: &[(Item, u32)]| Some(crate::structures::scatter(items.iter().map(|(item, n)| Stack::new(*item, *n)), t ^ crate::world::terrain::world_seed() as u64));
    // Беседка пустая: верстак, печь и сундуки туда игрок ставит сам. У стогов — верстак
    // и сундук с едой и верёвками.
    let raw = Item::Fish(crate::fishing::species::Species::Sardine);
    let hay = chest(&[(Item::CookedFish, 2), (raw, 1), (Item::Rope, 2), (Item::Fiber, 4)]);
    let hay_at = |p: Vec2| {
        let w = l.hay + rot(p, l.hay_yaw);
        Vec3::new(w.x, l.level - 0.04, w.y)
    };
    spawn.write(SpawnPlaced { item: Item::Workbench, at: hay_at(Vec2::new(0.1, -2.4)), yaw: l.hay_yaw, store: None });
    spawn.write(SpawnPlaced { item: Item::Chest, at: hay_at(Vec2::new(2.4, -1.5)), yaw: l.hay_yaw, store: hay });
    if (l.hay.x * 7.0) as i32 % 2 == 0 {
        spawn.write(SpawnPlaced { item: Item::Chest, at: hay_at(Vec2::new(-2.6, -1.8)), yaw: l.hay_yaw + 0.4, store: None });
    }
}

/// /campkit — выдать стартовые вещи лагеря ещё раз (для проверок).
fn kit_cmd(mut cmds: MessageReader<crate::chat::ChatCommand>, mut kit: MessageWriter<CampKit>) {
    for c in cmds.read() {
        if c.0.trim() == "campkit" {
            kit.write(CampKit);
        }
    }
}

// ---------- Лифт ----------

/// Стоит ли игрок в клетке.
/// Мультиплеер: лифт вызвал или отправил другой игрок. Стою в клетке — еду вместе с ней.
pub fn remote_lift(world: &mut World, stop: usize) {
    let stop = stop.min(STOPS - 1);
    let Some((top, here)) = world.query::<(&Cage, &Transform)>().iter(world).next().map(|(c, t)| (c.top, t.translation)) else {
        return;
    };
    let me = world.query_filtered::<&Transform, (With<Player>, Without<Cage>)>().iter(world).next().map(|t| t.translation);
    let carry = me.is_some_and(|p| in_cage(p, here));
    let mut ride = world.resource_mut::<Ride>();
    if ride.stop != stop {
        ride.start(&Cage { top }, here.y, stop, carry);
    }
}

/// Хост: лифт уже едет, значит просьба гостя опоздала. Остановка хоста — её и вернуть гостю.
pub fn lift_busy(world: &World) -> Option<usize> {
    world.get_resource::<Ride>().filter(|r| r.active).map(|r| r.stop)
}

fn in_cage(p: Vec3, cage: Vec3) -> bool {
    let d = (p - cage).abs();
    d.x < 1.05 && d.z < 1.05 && (p.y - cage.y).abs() < 0.9
}

fn lift_aim(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    player: Query<&Transform, With<Player>>,
    cages: Query<(Entity, &Cage, &Transform)>,
    ride: Res<Ride>,
    panel: Res<lift_panel::LiftPanel>,
    mut interact: ResMut<Interact>,
) {
    let (Ok(cam), Ok(ptf)) = (camera.single(), player.single()) else {
        return;
    };
    if ride.active {
        return;
    }
    let me = ptf.translation;
    for (e, c, tf) in &cages {
        let here = tf.translation;
        if in_cage(me, here) {
            let text = match panel.open {
                false => "[E] Панель лифта",
                true if panel.want == ride.stop => "[E] Закрыть",
                true => "[E] Ехать сразу",
            };
            // Стена или блок вплотную к лицу не отменяют панель: игрок уже внутри.
            let d = interact.wall.map_or(0.6, |w| w.min(0.6));
            interact.offer(e, d, text.into());
            continue;
        }
        if let Some(d) = ray_hit(cam, here + Vec3::Y * 1.1, 1.2) {
            interact.offer(e, d, "Клетка лифта: встань внутрь и нажми E".into());
            continue;
        }
        // Клетка на другой остановке: её можно вызвать.
        // Только глядя на ствол: раньше вызов перебивал E у всего, что стоит рядом с лифтом.
        if let Some(s) = call_stop(c, me).filter(|s| *s != ride.stop) {
            let at = c.top.with_y(c.stop_y(s) + 1.2);
            if let Some(d) = ray_hit_far(cam, at, 1.5, 5.5) {
                interact.offer_at(e, d, "[E] Вызвать лифт".into(), at);
            }
        }
    }
}

/// Как `ray_hit`, но со своей дальностью: до шара `r` в точке `at` вдоль взгляда.
fn ray_hit_far(cam: &GlobalTransform, at: Vec3, r: f32, reach: f32) -> Option<f32> {
    let to = at - cam.translation();
    let along = to.dot(cam.forward().as_vec3());
    let off = (to.length_squared() - along * along).max(0.0).sqrt();
    (along > 0.0 && along < reach && off < r).then_some((along - r).max(0.1))
}

/// Остановка, у которой стоит игрок.
fn call_stop(c: &Cage, me: Vec3) -> Option<usize> {
    (0..STOPS).find(|s| (me.xz() - c.top.xz()).length() < 4.0 && (me.y - c.stop_y(*s)).abs() < 2.0)
}

#[allow(clippy::too_many_arguments)]
fn lift_use(
    keys: Res<ButtonInput<KeyCode>>,
    interact: Res<Interact>,
    chat: Res<crate::chat::ChatState>,
    ui: Res<crate::inventory::InventoryUi>,
    cages: Query<(&Cage, &Transform)>,
    player: Query<&Transform, (With<Player>, Without<Cage>)>,
    mut ride: ResMut<Ride>,
    mut panel: ResMut<lift_panel::LiftPanel>,
) {
    if ride.active || panel.open || chat.open || ui.open || !keys.just_pressed(KeyCode::KeyE) {
        return;
    }
    let Some((c, tf)) = interact.target.and_then(|e| cages.get(e).ok()) else {
        return;
    };
    let Ok(ptf) = player.single() else {
        return;
    };
    let here = tf.translation;
    if in_cage(ptf.translation, here) {
        panel.show(ride.stop);
    } else if let Some(stop) = call_stop(c, ptf.translation).filter(|s| *s != ride.stop) {
        // Вызов: едет пустая.
        ride.start(c, here.y, stop, false);
    }
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Клетка едет по стволу (с игроком внутри или пустая по вызову).
fn ride(
    time: Res<Time>,
    mut ride: ResMut<Ride>,
    mut kick: ResMut<ViewKick>,
    mut cages: Query<&mut Transform, (With<Cage>, Without<Player>)>,
    mut player: Query<&mut Transform, With<Player>>,
    mut items: Query<&mut Transform, (With<crate::drops::Dropped>, Without<Cage>, Without<Player>)>,
) {
    if !ride.active {
        if let Ok(tf) = cages.single() {
            mine::set_cage_y(tf.translation.y);
        }
        mine::set_riding(false);
        return;
    }
    ride.t += time.delta_secs() / ride.secs.max(0.1);
    let t = ride.t.min(1.0);
    let y = ride.from + (ride.to - ride.from) * ease(t);
    let Ok(mut ctf) = cages.single_mut() else {
        return;
    };
    // Игрок стоит на полу клетки, где она была до этого кадра. Сравнивать с новой высотой нельзя:
    // при подвисании кадра клетка уезжает больше чем на 2 м, игрока «теряло», он падал на клетку
    // и камера дёргалась (приседание при приземлении).
    let was = ctf.translation.y;
    ctf.translation.y = y;
    mine::set_cage_y(y);
    // Стоит на полу клетки, хотя поехала она «пустой» (вызвал друг, запрыгнул на ходу): едет вместе с ней,
    // иначе пол уходил из-под ног и игрок падал и подскакивал всю дорогу.
    if !ride.carry
        && let Ok(ptf) = player.single()
    {
        let off = (ptf.translation.xz() - ctf.translation.xz()).abs().max_element();
        ride.carry = off < 1.05 && ptf.translation.y > was - 0.1 && ptf.translation.y < was + 0.4;
    }
    // Вещи на полу клетки едут с ней.
    for mut itf in &mut items {
        let d = itf.translation - ctf.translation.with_y(was);
        if d.x.abs() < 1.2 && d.z.abs() < 1.2 && d.y > -0.15 && d.y < 0.8 {
            itf.translation.y += y - was;
        }
    }
    if ride.carry {
        // По клетке игрок ходит сам (`player::movement`), мы меняем только высоту.
        match player.single_mut() {
            Ok(mut ptf) if (ptf.translation.xz() - ctf.translation.xz()).abs().max_element() < 1.3 && (ptf.translation.y - was).abs() < 2.0 => {
                ptf.translation.y = y;
            }
            // Перенесло из клетки (возрождение, команда): дальше едет пустая.
            _ => ride.carry = false,
        }
    }
    // Тряски в пути нет: камера дрожала каждый кадр (правки 2026-12-19), остался толчок на остановке.
    mine::set_riding(ride.carry);
    if ride.t >= 1.0 {
        ride.active = false;
        mine::set_riding(false);
        if ride.carry {
            kick.power = kick.power.max(0.35);
        }
    }
}

/// Тросы тянутся от колеса до верхней рамы клетки, где бы она ни была.
fn ropes(cages: Query<&Transform, (With<Cage>, Without<Rope>)>, mut ropes: Query<(&Rope, &mut Transform)>) {
    let Ok(cage) = cages.single() else {
        return;
    };
    let bottom = cage.translation.y + CAGE_FRAME;
    for (r, mut tf) in &mut ropes {
        let len = (r.top - bottom).max(0.05);
        tf.translation.y = bottom + len * 0.5;
        tf.scale.y = len;
    }
}

/// /lift — встать в клетку и поехать (для проверок без клавиш).
fn lift_cmd(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    cages: Query<(&Cage, &Transform)>,
    mut player: Query<&mut Transform, (With<Player>, Without<Cage>)>,
    mut ride: ResMut<Ride>,
    mut panel: ResMut<lift_panel::LiftPanel>,
) {
    for c in cmds.read() {
        // /lift panel — встать в клетку и открыть панель.
        if c.0.trim() == "lift panel" {
            if let (Ok((_, tf)), Ok(mut ptf)) = (cages.single(), player.single_mut()) {
                ptf.translation = tf.translation + Vec3::new(0.0, 0.02, 0.3);
                panel.show(ride.stop);
            }
            continue;
        }
        // /lift — вниз или наверх, /lift 2 — на этаж 2, /lift 0 — на поверхность.
        let Some(rest) = c.0.trim().strip_prefix("lift").filter(|_| !ride.active) else {
            continue;
        };
        let stop = rest.trim().parse::<usize>().unwrap_or(if ride.stop == 0 { 1 } else { 0 });
        if stop >= STOPS || stop == ride.stop {
            continue;
        }
        let (Ok((cage, tf)), Ok(mut ptf)) = (cages.single(), player.single_mut()) else {
            continue;
        };
        ptf.translation = tf.translation + Vec3::new(0.0, 0.02, 0.3);
        ride.start(cage, tf.translation.y, stop, true);
    }
}

/// Смотрит ли камера на стог вблизи.
pub fn hay_hit(cam: &GlobalTransform, tf: &Transform) -> bool {
    ray_hit(cam, tf.translation + Vec3::Y * tf.scale.y, 1.3 * tf.scale.x).is_some()
}

/// Коса по стогу: пшеница в инвентарь, соломенная труха, стог проседает; последний удар — стога нет.
#[allow(clippy::too_many_arguments)]
fn mow_hay(
    mut commands: Commands,
    time: Res<Time>,
    mut strikes: MessageReader<crate::hands::Strike>,
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    mut stacks: Query<(Entity, &mut Haystack, &mut Transform)>,
    mut obstacles: ResMut<Obstacles>,
    mut gain: MessageWriter<crate::inventory::Gain>,
    mut debris: ResMut<crate::mining::debris::DebrisAssets>,
    (mut materials, rules): (ResMut<Assets<StandardMaterial>>, Res<crate::rules::Rules>),
) {
    let Ok(cam) = camera.single() else {
        strikes.clear();
        return;
    };
    let mut rng = crate::mining::debris::Rng(0x9E37_79B9 ^ (time.elapsed_secs() * 977.0) as u64);
    for s in strikes.read() {
        let hit = stacks.iter().find_map(|(e, _, tf)| {
            let c = tf.translation + Vec3::Y * 1.0 * tf.scale.y;
            ray_hit(cam, c, 1.3 * tf.scale.x).map(|_| (e, c))
        });
        let Some((e, c)) = hit else {
            continue;
        };
        if s.tool != crate::inventory::Tool::Scythe {
            continue;
        }
        let Ok((_, mut h, mut tf)) = stacks.get_mut(e) else {
            continue;
        };
        h.hp = if rules.creative() { 0 } else { h.hp.saturating_sub(1) };
        crate::sound::play_at(crate::sound::SfxId::HayBreak, c);
        gain.write(crate::inventory::Gain { item: Item::Wheat, count: 1, at: c, wear: 0, mods: None });
        let straw = vec![[0.92, 0.78, 0.40], [0.78, 0.60, 0.28]];
        debris.burst(
            &mut commands,
            &mut materials,
            &mut rng,
            crate::mining::debris::Burst {
                at: c,
                spread: Vec3::splat(0.4),
                count: if h.hp == 0 { 40 } else { 10 },
                colors: straw,
                size: (0.04, 0.12),
                speed: 2.0,
                up: 2.5,
                push: Vec3::ZERO,
                life: 1.8,
            },
        );
        if h.hp == 0 {
            obstacles.remove(h.obstacle, tf.translation.xz());
            commands.entity(e).despawn();
        } else {
            // Стог проседает: ниже и чуть уже.
            let k = 0.45 + 0.55 * h.hp as f32 / HAY_HP as f32;
            tf.scale = Vec3::new(0.8 + 0.2 * k, k, 0.8 + 0.2 * k);
        }
    }
}

#[cfg(test)]
mod roof_tests {
    use super::*;

    /// Крыша беседки: изнутри держит голову, сверху на ней стоят, вдоль ската можно идти.
    #[test]
    fn gazebo_roof_is_solid() {
        let level = layout::get().level;
        let c = Vec3::new(GAZEBO.x, 0.0, GAZEBO.y);
        // Полёт вверх в середине беседки: голова упирается в крышу.
        let feet = level + DECK + 3.0;
        let m = crate::structures::collide::step(c.with_y(feet), c.with_y(feet + 3.0), 0.3, 1.75, false);
        assert!(m.bumped && m.pos.y + 1.75 <= level + roof_height(Vec2::ZERO) + 0.01, "голова прошла сквозь крышу: {:?}", m.pos);
        // Сверху у края: есть пол — крыша, а не воздух.
        let edge = c + Vec3::new(GAZEBO_HALF, 0.0, 0.0);
        let top = level + roof_height(Vec2::new(GAZEBO_HALF, 0.0)) + 0.6;
        let m = crate::structures::collide::step(edge.with_y(top), edge.with_y(top - 0.2), 0.3, 1.75, false);
        assert!(m.floor.is_some_and(|f| f > level + 2.0), "на крыше не стоится: {:?}", m.floor);
        // Полёт в любую сторону с любой скоростью: сквозь скат не проходит ни вверх, ни вниз.
        for k in 0..400 {
            let a = k as f32 * 0.73;
            let speed = [2.0, 9.0, 18.0, 26.0][k % 4] / 60.0;
            let up = k % 2 == 0;
            let r = GAZEBO_HALF * 0.8 * ((k % 7) as f32 / 7.0);
            let off = Vec2::new(a.cos(), a.sin()) * r;
            let y = level + roof_height(off) + if up { -2.6 } else { 2.0 };
            let mut p = Vec3::new(GAZEBO.x + off.x, y, GAZEBO.y + off.y);
            let dir = Vec3::new((a * 2.3).cos() * 0.5, if up { 1.0 } else { -1.0 }, (a * 1.7).sin() * 0.5).normalize();
            for _ in 0..200 {
                let s = crate::structures::collide::step(p, p + dir * speed, 0.3, 1.75, false);
                p = s.pos;
                if let Some(f) = s.floor {
                    p.y = p.y.max(f);
                }
                let off = p.xz() - GAZEBO;
                // Вышел за край крыши — дальше не проверяем.
                if off.abs().max_element() > GAZEBO_HALF + ROOF_OVERHANG - 0.3 {
                    break;
                }
                let roof = level + roof_height(off);
                assert!(if up { p.y + 1.62 < roof + 0.25 } else { p.y > roof - 0.25 }, "сквозь крышу ({k}, вверх {up}): {p}, крыша {roof}");
            }
        }
    }
}
