//! Добыча: удары инструментом по пальмам, камням, кустам, траве и земле.
//!
//! Деревья как в Oxide: у дерева запас 1.0, каждый удар отнимает кусок и сразу даёт древесину.
//! После первого удара на стволе красный крестик; попал в него — двойной урон и больше древесины,
//! крестик переезжает дальше по спирали. Запас кончился — дерево разлетается, бонус за сруб.
//! Камни бьются киркой и разлетаются на куски. Коса (и слабее меч) косит траву.
//! Кирка по земле копает яму: шаром или ровным квадратом (G переключает).

pub mod bedrock;
pub mod debris;
pub mod hit_fx;
pub mod top_hit;
pub mod marks;
pub mod terraform;

use crate::hands::Strike;
use crate::inventory::{Gain, Item, Tool};
use crate::nature::{Body, CutGrass, Kind, Obstacles, Pieces, ROCK_PALETTES, Solid, rocks};
use crate::player::{Player, PlayerCamera};
use crate::water::WATER_Y;
use crate::world::{GroundChanged, chunks_of_node, terrain};
use bevy::prelude::*;
use debris::{Burst, DebrisAssets, Rng};
use marks::{MarkAssets, Scar, Stuff};

/// Дальше этого инструмент не достаёт, м.
pub const REACH: f32 = 3.2;
/// Насколько близко к центру крестика нужно попасть, м.
const MARK_HIT: f32 = 0.3;
/// Шанс, что удар по клёну стряхнёт жёлудь.
const ACORN_HIT_CHANCE: f32 = 0.18;

/// Форма ямы при копании.
#[derive(Resource, Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum DigShape {
    /// Круглая ямка шаром.
    #[default]
    Ball,
    /// Ровная квадратная ступенька с плоским дном.
    Square,
}

/// Проверка без мыши (/hit n): столько ударов подряд тем, что в руке.
#[derive(Resource, Default)]
pub struct AutoStrike(pub u32);

/// Сколько земли и песка накопано, но ещё не выдано целой штукой.
#[derive(Resource, Default)]
struct DigBank {
    dirt: f32,
    sand: f32,
    stone: f32,
}

/// Крестик на стволе: где он (доля поворота вокруг ствола и высота), какой по счёту.
#[derive(Component)]
struct Marked {
    cross: Entity,
    /// Направление к игроку при первом ударе (угол вокруг ствола).
    base_angle: f32,
    base_height: f32,
    step: u32,
    pos: Vec3,
    /// У камня: точка первого удара, крестик бродит вокруг неё по видимым граням.
    anchor: Vec3,
}

/// Красный крестик (только картинка, без столкновений).
#[derive(Component)]
pub struct Cross {
    born: f32,
    /// «Шлёп» при появлении. Крестик на стволе висит в осях дерева от его корня:
    /// масштаб тянул бы его к корню, поэтому без шлепка.
    pop: bool,
}

/// Объект вздрагивает от удара.
#[derive(Component)]
struct Wobble {
    rest: Quat,
    axis: Vec3,
    t: f32,
    strength: f32,
}

pub struct MiningPlugin;

impl Plugin for MiningPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DigShape>()
            .init_resource::<DigBank>()
            .init_resource::<AutoStrike>()
            .add_message::<top_hit::Sparkle>()
            .init_resource::<DebrisAssets>()
            .init_resource::<terraform::Terraform>()
            .add_message::<ChunkBroken>()
            .add_systems(Startup, (setup, top_hit::setup, bedrock::setup, terraform::spawn_bar))
            .add_systems(
                Update,
                (
                    (aim, crate::craft::station_aim, auto_strike, strike).chain(),
                    debris::update,
                    (hit_fx::on_impact, top_hit::on_impact).after(strike),
                    (top_hit::warm, top_hit::update, top_hit::sparkle),
                    wobble,
                    pulse_cross,
                    marks::cleanup,
                    marks::drop_broken,
                    near_cmd,
                    bedrock::rebuild,
                    (terraform::switch_mode, terraform::apply, terraform::rings, terraform::update_bar)
                        .run_if(crate::menu::playing),
                ),
            );
    }
}

fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut foliage: ResMut<Assets<crate::nature::FoliageMaterial>>,
    mut wind: ResMut<crate::nature::WindDriven>,
) {
    let marks = MarkAssets::new(&mut images, &mut materials, &mut foliage);
    wind.0.push(marks.cross_sway.clone());
    commands.insert_resource(marks);
}

fn auto_strike(
    time: Res<Time>,
    mut auto: ResMut<AutoStrike>,
    inv: Res<crate::inventory::Inventory>,
    mut wait: Local<f32>,
    mut out: MessageWriter<Strike>,
    (aim, mut impacts): (Res<crate::viewmodel::AimHit>, MessageWriter<crate::viewmodel::ToolImpact>),
) {
    if auto.0 == 0 {
        return;
    }
    *wait -= time.delta_secs();
    if *wait > 0.0 {
        return;
    }
    *wait = 0.35;
    auto.0 -= 1;
    if let Some(tool) = inv.held().and_then(Item::tool) {
        out.write(Strike { tool });
        // Как настоящий удар: эффекты попадания (hit_fx) тоже.
        impacts.write(crate::viewmodel::ToolImpact { tool, target_kind: aim.kind, hit_point: aim.point, normal: aim.normal, shape: Default::default() });
    }
}

/// Что под киркой на поверхности: глубже `STONE_DEPTH` — камень, выше — как было на поверхности.
fn ground_under(q: Vec3) -> Ground {
    let (nx, nz) = (q.x.round() as i32, q.z.round() as i32);
    let depth = terrain::natural_height(nx, nz) - terrain::node_height(nx, nz);
    if depth > bedrock::STONE_DEPTH { Ground::Cliff } else { terrain::natural_ground(nx, nz) }
}

/// Отлетела глыба камня (для шахты: из рудоносной выпадает самородок).
#[derive(Message, Clone, Copy, Debug)]
pub struct ChunkBroken {
    pub owner: Entity,
    pub at: Vec3,
    /// Была ли в глыбе руда (`rocks::Chunk::tint`).
    pub ore: bool,
    /// Удача лезвия: выпадет лишний кристалл.
    pub lucky: bool,
}

/// Во что попал луч взгляда.
pub enum Hit {
    Solid(Entity, Vec3),
    Ground(Vec3),
}

/// Идёт по лучу взгляда мелкими шагами: первым попавшийся объект или земля.
pub fn trace(origin: Vec3, dir: Vec3, solids: &[(Entity, Transform, Body)]) -> Option<Hit> {
    let mut t = 0.15;
    while t <= REACH {
        let q = origin + dir * t;
        for (e, tf, body) in solids {
            if body.contains(tf, q) {
                return Some(Hit::Solid(*e, q));
            }
        }
        let hit = if crate::seacave::under_bed(origin) > 0.3 && crate::seacave::inside(q) {
            crate::seacave::solid(q)
        } else if crate::camp::oldmine::inside(q) {
            crate::camp::oldmine::solid(q)
        } else if crate::camp::mine::inside(q) && !crate::camp::layout::in_shaft(q.x, q.z) {
            crate::camp::mine::solid(q)
        } else {
            q.y < crate::camp::mine::ground(q)
        };
        if hit {
            return Some(Hit::Ground(q));
        }
        t += 0.03;
    }
    None
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn strike(
    mut commands: Commands,
    time: Res<Time>,
    mut strikes: MessageReader<Strike>,
    (camera, reeds): (Query<&GlobalTransform, With<PlayerCamera>>, Query<&crate::world::brooks::Reeds>),
    player: Query<&Transform, (With<Player>, Without<Solid>)>,
    mut solids: Query<
        (Entity, &mut Solid, &mut Transform, Option<&mut Marked>, Option<&Mesh3d>, Option<&mut Pieces>, Has<crate::nature::OreOutcrop>, Has<crate::nature::BerryBush>),
        Without<Player>,
    >,
    (mut crosses, wobbles): (CrossQuery, Query<&Wobble>),
    (mut marks, mut mesh_assets, blockers, rock_models): (
        ResMut<MarkAssets>,
        ResMut<Assets<Mesh>>,
        Res<crate::craft::Blockers>,
        Res<crate::nature::RockModels>,
    ),
    mut scars: Query<(Entity, &mut Scar, &mut MeshMaterial3d<StandardMaterial>)>,
    mut debris: ResMut<DebrisAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    (mut obstacles, mut kick, anim_lib, mut landed, inv, mut notice, rules): (
        ResMut<Obstacles>,
        ResMut<crate::player::ViewKick>,
        Res<crate::viewmodel::AnimLibrary>,
        MessageWriter<crate::viewmodel::bridge::StrikeLanded>,
        Res<crate::inventory::Inventory>,
        ResMut<crate::inventory::Notice>,
        Res<crate::rules::Rules>,
    ),
    shape: Res<DigShape>,
    mut bank: ResMut<DigBank>,
    (mut gain, mut cut, mut broken): (MessageWriter<Gain>, MessageWriter<CutGrass>, MessageWriter<ChunkBroken>),
    (mut changed, mut used, mut mine_dig, mut sea_dig, mut old_dig, mut till): (
        MessageWriter<GroundChanged>,
        MessageWriter<crate::inventory::ToolUsed>,
        MessageWriter<crate::camp::underground::MineDig>,
        MessageWriter<crate::seacave::SeaDig>,
        MessageWriter<crate::camp::oldmine::OldDig>,
        MessageWriter<crate::farm::TillHit>,
    ),
) {
    let (Ok(cam), Ok(ptf)) = (camera.single(), player.single()) else {
        strikes.clear();
        return;
    };
    let now = time.elapsed_secs();
    for s in strikes.read() {
        // Удочка и корзина не бьют: ими занимается рыбалка.
        if matches!(s.tool, Tool::Rod | Tool::Basket) {
            continue;
        }
        // Коса на ПКМ вспахивает землю (`farm`), а не косит.
        if s.tool == Tool::Scythe && crate::farm::take_tilling() {
            till.write(crate::farm::TillHit { origin: cam.translation(), dir: cam.forward().as_vec3() });
            landed.write(crate::viewmodel::bridge::StrikeLanded(crate::viewmodel::viewmodel_anim::Material::Dirt));
            continue;
        }
        // Молот бьёт как кирка, но в шахте пробивает ход 3×3 (underground::apply_digs).
        let hammer = s.tool == Tool::Hammer;
        let as_pick = crate::hands::Strike { tool: if hammer { Tool::Pickaxe } else { s.tool } };
        let s = &as_pick;
        let origin = cam.translation();
        let dir = cam.forward().as_vec3();
        let mut rng = Rng(0x9E37_79B9 ^ (now * 1000.0) as u64 ^ ((origin.x * 77.0) as u64) << 20);
        // Лезвие с наковальни: сила удара и шанс лишнего предмета.
        let mods = inv.held_mods();
        // Креатив: дерево и камень — с одного удара.
        let power = if rules.creative() { 1.0e4 } else { mods.power() };
        let lucky = rng.next() < mods.luck();
        let extra = u32::from(lucky) + u32::from(rng.next() < mods.bounty());
        let near: Vec<(Entity, Transform, Body)> = solids
            .iter()
            .filter(|(_, sd, tf, ..)| tf.translation.distance(origin) < REACH + sd.body.reach())
            .map(|(e, sd, tf, ..)| (e, *tf, sd.body))
            .collect();
        let hit = trace(origin, dir, &near);
        // Верстак или печь ближе цели: удар достаётся им (см. craft::hit_station).
        let hit_t = match hit {
            Some(Hit::Solid(_, q) | Hit::Ground(q)) => q.distance(origin),
            None => REACH,
        };
        if blockers.ray(origin, dir, REACH).is_some_and(|t| t < hit_t) {
            continue;
        }
        // Ближе цели блок постройки: удар достаётся ему (building::breaking).
        if crate::building::grid::ray(origin, dir, REACH).is_some_and(|h| h.t < hit_t + crate::building::BEHIND) {
            continue;
        }
        debug!("удар {:?}: {} рядом, {}", s.tool, near.len(), match hit {
            Some(Hit::Solid(_, q)) => format!("объект {q}"),
            Some(Hit::Ground(q)) => format!("земля {q}"),
            None => "мимо".into(),
        });

        // Стена постройки или вещь (бочка, кровать) ближе цели: земля и трава за ней ни при чём.
        if s.tool == Tool::Axe
            && let Some(t) = crate::structures::collide::ray(origin, dir, REACH).filter(|(t, _)| *t < hit_t)
        {
            // У вещей свой звук (`structures::props::hit`), стены деревянные.
            if !t.1 {
                use crate::viewmodel::viewmodel_anim::Material as M;
                landed.write(crate::viewmodel::bridge::StrikeLanded(M::Wood));
                kick.power = anim_lib.common.kick;
                kick.side = 0.0;
            }
            continue;
        }

        // Коса косит траву только там, куда смотришь (луч взгляда упёрся в землю рядом),
        // меч и топор — так же, если не попали во что-то. Смотришь вверх — ничего не косится.
        // В шахте и в стволе лифта травы нет (там любая точка ниже рельефа).
        let underground = origin.y < crate::camp::mine::MINE_TOP
            || crate::structures::fort::inside(origin)
            || crate::camp::layout::in_shaft(origin.x, origin.z) && origin.y < terrain::surface_y(origin.x, origin.z);
        let mow = match s.tool {
            _ if underground => None,
            Tool::Scythe => Some(crate::nature::SCYTHE_CUT),
            Tool::Sword | Tool::Axe if !matches!(hit, Some(Hit::Solid(..))) => Some(0.7),
            _ => None,
        };
        // Камыш стоит стеной над водой: коса достаёт его и взглядом в стебли, а не только под ноги.
        let reed = (mow.is_some() && s.tool == Tool::Scythe)
            .then(|| crate::world::brooks::reed_ray(reeds.iter().flat_map(|r| r.spots.iter().copied()), origin, dir, MOW_REACH))
            .flatten();
        let mow_at = reed.or_else(|| ground_point(origin, dir, MOW_REACH)).filter(|_| mow.is_some());
        // Что задели (для хитстопа модуля анимаций): камень, дерево, земля, трава.
        {
            use crate::viewmodel::viewmodel_anim::Material as M;
            let m = match hit {
                Some(Hit::Solid(e, _)) => solids.get(e).ok().map(|(_, sd, ..)| match sd.kind {
                    Kind::Palm => M::Wood,
                    Kind::Rock => M::Rock,
                    Kind::Bush => M::Grass,
                }),
                // Топор звучит тем, во что попал: шорох травы шёл на каждый его удар (правки 2026-12-19).
                Some(Hit::Ground(_)) if mow.is_some() && s.tool != Tool::Axe => Some(M::Grass),
                Some(Hit::Ground(q)) if q.y < crate::camp::mine::MINE_TOP || crate::structures::fort::inside(origin) => Some(M::Rock),
                // Слой камня на дне ямы и голые скалы звучат камнем (правка 2026-12-18).
                Some(Hit::Ground(q)) if ground_under(q) == Ground::Cliff => Some(M::Rock),
                Some(Hit::Ground(_)) => Some(M::Dirt),
                None if mow_at.is_some() && s.tool != Tool::Axe => Some(M::Grass),
                None => None,
            };
            if let Some(m) = m {
                landed.write(crate::viewmodel::bridge::StrikeLanded(m));
            }
        }
        let mut wear = false;
        if let Some(r) = mow
            && let Some(at) = mow_at
            && at.xz().distance(ptf.translation.xz()) < MOW_REACH
        {
            cut.write(CutGrass {
                at: at.xz(),
                r,
                from: at + Vec3::Y * 0.3,
                extra,
            });
            // Коса тупится только о траву, меч и топор — нет.
            wear = s.tool == Tool::Scythe;
        }
        // Попали во что-то — толчок камеры (по воздуху не трясёт).
        // Топор по пальме (удар сверху в ствол): камера кивает вниз на 1,5° и плавно возвращается.
        let chop = s.tool == Tool::Axe
            && matches!(hit, Some(Hit::Solid(e, _)) if solids.get(e).is_ok_and(|(_, sd, ..)| sd.kind == Kind::Palm));
        if chop {
            kick.power = 0.75 * anim_lib.common.kick;
            kick.side = 0.0;
        } else if hit.is_some() {
            kick.power = anim_lib.common.kick;
            kick.side = if matches!(s.tool, Tool::Axe | Tool::Sword) { -1.0 } else { 0.0 };
        }
        match hit {
            Some(Hit::Solid(e, q)) => {
                let Ok((_, mut sd, mut tf, mark, m3d, pieces, outcrop, berry)) = solids.get_mut(e) else {
                    continue;
                };
                // Копия: ниже из тех же ассетов строятся наклейки.
                let mesh_copy = m3d.and_then(|m| mesh_assets.get(&m.0)).cloned();
                let mesh = mesh_copy.as_ref();
                // Трещина или дыра там, куда пришёлся удар (по пальме и камню).
                let surface = match sd.kind {
                    Kind::Palm => sd.body.trunk_at(tf.translation, q.y).map(|(c, r)| {
                        let out = (q - c).with_y(0.0).normalize_or(-dir.with_y(0.0).normalize_or(Vec3::X));
                        (c + out * (r + 0.006), out, Some(r + 0.006), Stuff::Wood)
                    }),
                    Kind::Rock => mesh
                        .and_then(|m| mesh_ray(m, &tf, origin, dir))
                        .map(|(p, n)| (p, n, None, Stuff::Stone)),
                    Kind::Bush => None,
                };
                if let Some((p, out, bend, stuff)) = surface
                    && !matches!(s.tool, Tool::Scythe)
                {
                    marks::hit(
                        &mut commands, &mut marks, &mut mesh_assets, &mut scars, e, stuff, p, out, bend,
                        rng.next(), now, if stuff == Stuff::Stone { mesh.map(|m| (m, &*tf)) } else { None },
                    );
                }
                // Точка на настоящей поверхности (q — по упрощённой форме и бывает внутри модели):
                // отсюда летят искры и осколки, чтобы не застревать внутри камня.
                let face = surface.map_or(q, |(p, out, ..)| p + out * 0.04);
                // Вздрогнуть: ось поперёк удара.
                let axis = dir.cross(Vec3::Y).normalize_or(Vec3::X);
                // Удар во время дрожи: покой — прежний, иначе дерево так и осталось бы наклонённым.
                let rest = wobbles.get(e).map_or(tf.rotation, |w| w.rest);
                commands.entity(e).insert(Wobble {
                    rest,
                    axis,
                    t: 0.0,
                    strength: if sd.kind == Kind::Palm { 0.035 } else { 0.05 },
                });
                // Прочность тратится, только когда инструмент действительно добывает:
                // топор по пальме, кирка по камню, что угодно по кусту.
                wear |= matches!(
                    (sd.kind, s.tool),
                    (Kind::Palm, Tool::Axe) | (Kind::Rock, Tool::Pickaxe) | (Kind::Bush, _)
                );
                match sd.kind {
                    Kind::Palm => {
                        let dmg = match s.tool {
                            Tool::Axe => 0.12,
                            Tool::Sword => 0.05,
                            Tool::Pickaxe => 0.04,
                            Tool::Scythe => 0.03,
                            _ => 0.0,
                        };
                        let bonus = s.tool == Tool::Axe
                            && mark.as_ref().is_some_and(|m| m.pos.distance(q) < MARK_HIT);
                        // Древесина только за попадание в крестик: 2 штуки. Мимо — ничего.
                        let wood = if bonus { 2 } else { 0 };
                        sd.hp -= power * if bonus { dmg * 2.0 } else { dmg };
                        debug!("пальма: запас {:.2}, крестик {}", sd.hp, bonus);
                        // Клён даёт свою древесину.
                        let log_item = if sd.color == crate::nature::MAPLE_COLOR { Item::MapleWood } else { Item::Wood };
                        if wood > 0 {
                            gain.write(Gain {
                                item: log_item,
                                count: wood + extra,
                                at: q,
                                wear: 0,
                                mods: None,
                            });
                        }
                        // С клёна иногда падает жёлудь, а со срубленного — горсть (больше с большого дерева).
                        let maple = log_item == Item::MapleWood;
                        if maple && (sd.hp <= 0.0 || rng.next() < ACORN_HIT_CHANCE) {
                            let count = if sd.hp <= 0.0 { 2 + (sd.max_hp * 1.5).round() as u32 } else { 1 };
                            gain.write(Gain { item: Item::Acorn, count, at: q + Vec3::Y * 0.3, wear: 0, mods: None });
                        }
                        // Щепки от удара.
                        debris.burst(
                            &mut commands,
                            &mut materials,
                            &mut rng,
                            Burst {
                                at: q,
                                spread: Vec3::splat(0.05),
                                count: if bonus { 6 } else { 3 },
                                colors: vec![[0.66, 0.52, 0.34], [0.56, 0.43, 0.27], [0.86, 0.70, 0.46]],
                                size: (0.05, 0.1),
                                speed: 1.5,
                                up: 2.0,
                                push: -dir * 1.5,
                                life: 1.2,
                            },
                        );
                        if sd.hp <= 0.0 {
                            if let Some(m) = mark {
                                commands.entity(m.cross).despawn();
                            }
                            fell_palm(&mut commands, &mut debris, &mut materials, &mut rng, &tf, &sd, dir);
                            crate::level::earn(crate::level::TREE);
                            let young = crate::farm::trees::from_felled(rng.next());
                            if young > 0 {
                                gain.write(Gain { item: crate::farm::trees::sapling(maple), count: young, at: q + Vec3::Y * 0.5, wear: 0, mods: None });
                            }
                            // Последний удар: у пальмы 4 дерева, у большого клёна больше (по запасу).
                            gain.write(Gain {
                                item: log_item,
                                count: (4.0 * sd.max_hp).round().max(4.0) as u32,
                                at: q + Vec3::Y * 0.4,
                                wear: 0,
                                mods: None,
                            });
                            remove_solid(&mut commands, &mut obstacles, e, &sd, &tf);
                        } else if s.tool == Tool::Axe {
                            // Крестик только у топора. Ставится по дереву в покое (без дрожи от удара).
                            let rest_tf = tf.with_rotation(wobbles.get(e).map_or(tf.rotation, |w| w.rest));
                            update_mark(
                                &mut commands, &mut marks, &mut mesh_assets, &mut crosses, e, &sd, &rest_tf, mark,
                                mesh, bonus, origin, q, now,
                            );
                        }
                    }
                    Kind::Rock => {
                        let dmg = match s.tool {
                            Tool::Pickaxe => 1.0,
                            Tool::Axe => 0.25,
                            Tool::Sword => 0.2,
                            Tool::Scythe => 0.1,
                            _ => 0.0,
                        };
                        // Крестик на камне — у кирки: двойной урон и лишний камень.
                        // Удар считается по эллипсоиду, а крестик на гранях: меряем от луча взгляда.
                        let bonus = s.tool == Tool::Pickaxe
                            && mark.as_ref().is_some_and(|m| {
                                let v = m.pos - origin;
                                v.dot(dir) > 0.0 && v.cross(dir).length() < MARK_HIT + 0.05
                            });
                        // Молот сильнее кирки: камень за 2 удара, рудный выступ за 1.
                        if hammer {
                            sd.hp -= if outcrop { sd.max_hp } else { sd.max_hp * 0.5 * power + 0.01 };
                        } else {
                            sd.hp -= power * if bonus { dmg * 2.0 } else { dmg };
                        }
                        debug!("камень: запас {:.1}, крестик {}", sd.hp, bonus);
                        let pal = ROCK_PALETTES[sd.color.min(ROCK_PALETTES.len() - 1)];
                        // Чёрные камни Янтарного Леса дают чернит.
                        let rock_item = if sd.color == crate::nature::BLACK_ROCK { Item::Blackstone } else { Item::Stone };
                        let colors = vec![pal[0], pal[1]];
                        if s.tool == Tool::Pickaxe && !outcrop {
                            gain.write(Gain {
                                item: rock_item,
                                count: extra + if bonus { 2 } else { 1 },
                                at: q,
                                wear: 0,
                                mods: None,
                            });
                        }
                        debris.burst(
                            &mut commands,
                            &mut materials,
                            &mut rng,
                            Burst {
                                at: face,
                                spread: Vec3::splat(0.05),
                                count: 4,
                                colors: colors.clone(),
                                size: (0.06, 0.12),
                                speed: 1.8,
                                up: 2.5,
                                push: -dir * 1.5,
                                life: 1.2,
                            },
                        );
                        if s.tool == Tool::Pickaxe {
                            debris.sparks(&mut commands, &mut materials, &mut rng, face, -dir, if bonus { 9 } else { 5 });
                        }
                        // Большая глыба: каждые BIG_PIECE_HP ударов отваливается кусок,
                        // ближний к удару; ядро (кусок 0) — последним.
                        let mut mark = mark;
                        // Что осталось до удара: если камень разбит сразу целиком, оставшиеся глыбы тоже «отлетают».
                        let before_hit = pieces.as_ref().map(|p| (p.variant, p.mask));
                        // Меш после отлома: крестик ставим уже на него, а не на отбитые глыбы.
                        let mut fresh: Option<Mesh> = None;
                        if let Some(mut pc) = pieces
                            && sd.hp > 0.0
                        {
                            let keep = (sd.hp / pc.each).ceil() as u32;
                            let scale = tf.scale.x.max(0.01);
                            let local = tf.rotation.inverse() * (q - tf.translation) / scale;
                            if let Some(model) = rock_models.0.get(pc.variant) {
                                let before = pc.mask;
                                while pc.groups() > keep.max(1) {
                                    // Отлетают несколько глыб, ближних к удару, но только те, на которых
                                    // ничего не лежит: иначе верхние повисли бы в воздухе.
                                    let alive: Vec<usize> =
                                        (0..model.chunks.len()).filter(|i| pc.mask & (1 << i) != 0).collect();
                                    let mut gone: Vec<usize> = Vec::new();
                                    for _ in 0..pc.per {
                                        let mut near: Vec<usize> = alive
                                            .iter()
                                            .copied()
                                            .filter(|&i| pc.mask & (1 << i) != 0 && rocks::free(model, pc.mask, i))
                                            .collect();
                                        if near.is_empty() {
                                            near = alive.iter().copied().filter(|&i| pc.mask & (1 << i) != 0).collect();
                                        }
                                        let Some(&i) = near.iter().min_by(|&&a, &&b| {
                                            model.chunks[a].center.distance(local).total_cmp(&model.chunks[b].center.distance(local))
                                        }) else {
                                            break;
                                        };
                                        pc.mask &= !(1 << i);
                                        gone.push(i);
                                    }
                                    // Всё, что всё-таки осталось без опоры, осыпается следом.
                                    let fell = rocks::loose(model, pc.mask);
                                    pc.mask &= !fell;
                                    gone.extend((0..model.chunks.len()).filter(|i| fell & (1 << i) != 0));
                                    for &i in &gone {
                                        let ch = &model.chunks[i];
                                        let at = tf.translation + tf.rotation * (ch.center * scale);
                                        let r = ch.half * scale;
                                        debris.burst(
                                            &mut commands,
                                            &mut materials,
                                            &mut rng,
                                            Burst {
                                                at,
                                                spread: r * 0.6,
                                                count: 14,
                                                colors: colors.clone(),
                                                size: (0.08, 0.24),
                                                speed: 3.5,
                                                up: 3.5,
                                                push: dir * 1.0,
                                                life: 2.5,
                                            },
                                        );
                                        gain.write(Gain { item: rock_item, count: 1, at: at + Vec3::Y * 0.3, wear: 0, mods: None });
                                        broken.write(ChunkBroken { owner: e, at, ore: ch.tint.is_some(), lucky });
                                        // Трещины на отбитой глыбе висели бы в воздухе.
                                        for (se, sc, _) in scars.iter() {
                                            if sc.owner == e && sc.pos.distance(at) < r.max_element() * 1.3 {
                                                commands.entity(se).despawn();
                                            }
                                        }
                                        // Крестик снимаем при любом отломе: грань под ним могла пропасть.
                                        if let Some(m) = mark.take() {
                                            commands.entity(m.cross).despawn();
                                            commands.entity(e).remove::<Marked>();
                                        }
                                    }
                                    info!("камень: отбиты глыбы, осталось {}", pc.left());
                                    if pc.mask == 0 {
                                        sd.hp = 0.0;
                                        break;
                                    }
                                }
                                if pc.mask != 0 && pc.mask != before {
                                    fresh = Some(rocks::mesh(model, pc.mask));
                                }
                            }
                        }
                        let mesh = fresh.as_ref().or(mesh);
                        if sd.hp > 0.0 && s.tool == Tool::Pickaxe {
                            update_mark(
                                &mut commands, &mut marks, &mut mesh_assets, &mut crosses, e, &sd, &tf, mark,
                                mesh, bonus, origin, q, now,
                            );
                        } else if sd.hp <= 0.0 && outcrop {
                            // Рудный выступ: камня нет, кристалл роняет шахта (ore_drops).
                            if let Some(m) = mark {
                                commands.entity(m.cross).despawn();
                            }
                            debris.burst(
                                &mut commands,
                                &mut materials,
                                &mut rng,
                                Burst {
                                    at: tf.translation,
                                    spread: Vec3::splat(0.2),
                                    count: 18,
                                    colors,
                                    size: (0.06, 0.16),
                                    speed: 3.0,
                                    up: 3.0,
                                    push: -dir,
                                    life: 2.0,
                                },
                            );
                            // Иначе на месте выступа оставалось невидимое препятствие.
                            if let Some(id) = sd.obstacle {
                                obstacles.remove(id, tf.translation.xz());
                            }
                            broken.write(ChunkBroken { owner: e, at: tf.translation, ore: true, lucky });
                            commands.entity(e).remove::<Solid>();
                        } else if sd.hp <= 0.0 {
                            if let Some(m) = mark {
                                commands.entity(m.cross).despawn();
                            }
                            let Body::Ellipsoid { radii, .. } = sd.body else {
                                continue;
                            };
                            let volume = radii.x * radii.y * radii.z;
                            debris.burst(
                                &mut commands,
                                &mut materials,
                                &mut rng,
                                Burst {
                                    at: tf.translation + Vec3::Y * radii.y * 0.3,
                                    spread: radii * 0.6,
                                    count: (volume * 14.0).clamp(14.0, 50.0) as usize,
                                    colors,
                                    size: (0.12, 0.32 * radii.min_element().max(0.6)),
                                    speed: 4.0,
                                    up: 4.0,
                                    push: Vec3::ZERO,
                                    life: 3.0,
                                },
                            );
                            gain.write(Gain {
                                item: Item::Stone,
                                count: (sd.max_hp / 2.0).ceil() as u32,
                                at: tf.translation + Vec3::Y * radii.y * 0.5,
                                wear: 0,
                                mods: None,
                            });
                            if let Some((variant, left)) = before_hit
                                && let Some(model) = rock_models.0.get(variant)
                            {
                                for (i, ch) in model.chunks.iter().enumerate() {
                                    if left & (1 << i) != 0 {
                                        let at = tf.translation + tf.rotation * (ch.center * tf.scale.x);
                                        broken.write(ChunkBroken { owner: e, at, ore: ch.tint.is_some(), lucky });
                                    }
                                }
                            }
                            remove_solid(&mut commands, &mut obstacles, e, &sd, &tf);
                        }
                    }
                    Kind::Bush => {
                        sd.hp -= if s.tool == Tool::Pickaxe { 0.7 } else { 1.0 };
                        let greens = vec![[0.30, 0.55, 0.22], [0.22, 0.42, 0.16], [0.42, 0.66, 0.28]];
                        gain.write(Gain {
                            item: Item::Fiber,
                            count: 1 + extra,
                            at: q,
                            wear: 0,
                            mods: None,
                        });
                        let done = sd.hp <= 0.0;
                        debris.burst(
                            &mut commands,
                            &mut materials,
                            &mut rng,
                            Burst {
                                at: if done { tf.translation + Vec3::Y * 0.5 } else { q },
                                spread: Vec3::splat(if done { 0.5 } else { 0.1 }),
                                count: if done { 22 } else { 5 },
                                colors: greens,
                                size: (0.06, 0.16),
                                speed: 2.0,
                                up: 2.5,
                                push: Vec3::ZERO,
                                life: 1.6,
                            },
                        );
                        if done && berry {
                            gain.write(Gain { item: Item::Berries, count: 2 + (rng.next() * 3.0) as u32 + extra, at: tf.translation + Vec3::Y * 0.5, wear: 0, mods: None });
                        }
                        if done {
                            gain.write(Gain {
                                item: Item::Fiber,
                                count: 2,
                                at: tf.translation + Vec3::Y * 0.6,
                                wear: 0,
                                mods: None,
                            });
                            gain.write(Gain {
                                item: Item::Wood,
                                count: 1,
                                at: tf.translation + Vec3::Y * 0.4,
                                wear: 0,
                                mods: None,
                            });
                            remove_solid(&mut commands, &mut obstacles, e, &sd, &tf);
                        }
                    }
                }
                let _ = &mut tf;
            }
            // Камень подводных туннелей: кирка вынимает кусок (seacave::apply_digs), остальное — искры.
            // Раньше удар уходил в рельеф над головой и копал дно моря.
            Some(Hit::Ground(q)) if crate::seacave::under_bed(origin) > 0.3 && crate::seacave::inside(q) => {
                if s.tool == Tool::Pickaxe && !hammer {
                    sea_dig.write(crate::seacave::SeaDig { at: q, dir, lucky, remote: false });
                } else {
                    debris.sparks(&mut commands, &mut materials, &mut rng, q, -dir, 3);
                }
            }
            // Камень заброшенной шахты постройки (camp::oldmine::apply_digs).
            Some(Hit::Ground(q)) if crate::camp::oldmine::inside(q) => {
                if s.tool == Tool::Pickaxe && !hammer {
                    old_dig.write(crate::camp::oldmine::OldDig { at: q, dir, lucky, remote: false });
                } else {
                    debris.sparks(&mut commands, &mut materials, &mut rng, q, -dir, 3);
                }
            }
            // Камень шахты: кирка вынимает кусок в любую сторону (camp::underground::apply_digs).
            Some(Hit::Ground(q)) if q.y < crate::camp::mine::MINE_TOP && s.tool == Tool::Pickaxe => {
                mine_dig.write(crate::camp::underground::MineDig { at: q, dir, big: hammer, lucky });
            }
            Some(Hit::Ground(q)) if q.y < crate::camp::mine::MINE_TOP || crate::camp::layout::no_dig(q.x, q.z) => {
                debris.sparks(&mut commands, &mut materials, &mut rng, q, -dir, 3);
            }
            // Лопата копает так же, но только на поверхности (в шахте камень ей не по силам).
            Some(Hit::Ground(q)) if matches!(s.tool, Tool::Pickaxe | Tool::Shovel) => {
                let (nx, nz) = (q.x.round() as i32, q.z.round() as i32);
                let ground = ground_under(q);
                let before: Vec<(Entity, f32)> = solids
                    .iter()
                    .filter(|(_, _, tf, ..)| tf.translation.xz().distance(q.xz()) < SLUMP_RADIUS as f32 + 1.5)
                    .map(|(e, _, tf, ..)| (e, terrain::surface_y(tf.translation.x, tf.translation.z)))
                    .collect();
                // Удар вперёд (не под ноги) копает не глубже полуметра ниже ног: копая вперёд,
                // идёшь пологим спуском-траншеей, а не роешь яму-воронку. Вниз — без предела.
                let floor = if dir.y > -0.8 { ptf.translation.y - 0.5 } else { f32::MIN };
                let (amount, chunks) = dig(q, *shape, floor);
                if amount <= 0.0 {
                    // Дно ямы: глубже только над шахтой лагеря, в остальном мире — коренная порода.
                    if terrain::at_bottom(nx, nz) {
                        debris.sparks(&mut commands, &mut materials, &mut rng, q, -dir, 3);
                        notice.0 = Some("Дальше коренная порода: глубже копать можно только над шахтой".into());
                    }
                    continue;
                }
                used.write(crate::inventory::ToolUsed { tool: s.tool });
                changed.write(GroundChanged(chunks));
                // Объекты на краю ямы опускаются вместе с землёй.
                for (e, old) in before {
                    if let Ok((_, sd, mut tf, mark, ..)) = solids.get_mut(e) {
                        let dy = old - terrain::surface_y(tf.translation.x, tf.translation.z);
                        if dy > 0.01 {
                            tf.translation.y -= dy;
                            if let Some(id) = sd.obstacle {
                                obstacles.lower(id, tf.translation.xz(), dy);
                            }
                            if let Some(m) = mark {
                                commands.entity(m.cross).despawn();
                                commands.entity(e).remove::<Marked>();
                            }
                        }
                    }
                }
                let (item, colors, bank_v) = match ground {
                    Ground::Sand | Ground::Underwater => (
                        Item::Sand,
                        vec![[0.97, 0.85, 0.57], [0.84, 0.69, 0.44]],
                        &mut bank.sand,
                    ),
                    Ground::Cliff => (
                        Item::Stone,
                        vec![[0.58, 0.56, 0.60], [0.46, 0.45, 0.50]],
                        &mut bank.stone,
                    ),
                    Ground::Grass => (
                        Item::Dirt,
                        vec![[0.48, 0.32, 0.19], [0.36, 0.24, 0.14], [0.31, 0.56, 0.20]],
                        &mut bank.dirt,
                    ),
                };
                // Примерно штука за полкубометра.
                *bank_v += amount * 2.0;
                let n = bank_v.floor();
                if n >= 1.0 {
                    *bank_v -= n;
                    gain.write(Gain {
                        item,
                        // Не больше трёх штук за удар, что бы ни случилось с рельефом.
                        count: (n as u32).min(3) + extra,
                        at: q,
                        wear: 0,
                        mods: None,
                    });
                }
                let wet = q.y < WATER_Y;
                debris.burst(
                    &mut commands,
                    &mut materials,
                    &mut rng,
                    Burst {
                        at: q + Vec3::Y * 0.1,
                        spread: Vec3::new(0.3, 0.05, 0.3),
                        count: 8,
                        colors,
                        size: (0.06, 0.14),
                        speed: if wet { 1.0 } else { 2.0 },
                        up: if wet { 1.0 } else { 3.5 },
                        push: -dir * 1.0,
                        life: 1.4,
                    },
                );
            }
            _ => {}
        }
        if wear {
            used.write(crate::inventory::ToolUsed { tool: s.tool });
        }
    }
}

/// Луч взгляда длиной `REACH` проходит не дальше `reach` (с учётом размера объекта) от его точки.
fn near_ray(origin: Vec3, dir: Vec3, tf: &Transform, reach: f32) -> bool {
    let to = tf.translation - origin;
    // Глыба — коробка со скруглёнными углами, они выходят за `Body::reach` на треть; у ствола ещё и толщина.
    let r = reach * 1.35 + 0.5;
    // Сначала дешёвый отсев: почти все объекты далеко.
    let far = REACH + r;
    if to.length_squared() > far * far {
        return false;
    }
    (to - dir * to.dot(dir).clamp(0.0, REACH)).length_squared() <= r * r
}

/// Что под прицелом (для удара топором по пальме в стиле Oxide).
fn aim(
    camera: Query<&GlobalTransform, With<PlayerCamera>>,
    solids: Query<(Entity, &Solid, &Transform), Without<Player>>,
    mut target: ResMut<crate::hands::AimTarget>,
    mut aim_hit: ResMut<crate::viewmodel::AimHit>,
    outcrops: Query<(), With<crate::nature::OreOutcrop>>,
) {
    let Ok(cam) = camera.single() else {
        return;
    };
    let origin = cam.translation();
    let dir = cam.forward().as_vec3();
    let near: Vec<(Entity, Transform, Body)> = solids
        .iter()
        .filter(|(_, sd, tf)| near_ray(origin, dir, tf, sd.body.reach()))
        .map(|(e, sd, tf)| (e, *tf, sd.body))
        .collect();
    let hit = trace(origin, dir, &near);
    let kind = match hit {
        Some(Hit::Solid(e, _)) => solids.get(e).ok().map(|(_, sd, _)| sd.kind),
        _ => None,
    };
    if target.0 != kind {
        target.0 = kind;
    }
    // Точка и примерная нормаль для анимаций (выбор удара, хитстоп, ToolImpact).
    use crate::viewmodel::TargetKind as T;
    let fresh = match hit {
        Some(Hit::Ground(q)) => crate::viewmodel::AimHit { kind: T::Ground, point: Some(q), normal: Some(Vec3::Y) },
        Some(Hit::Solid(e, q)) => {
            let (center, k) = solids.get(e).map_or((q - dir, T::Rock), |(_, sd, tf)| {
                let k = match sd.kind {
                    Kind::Palm => T::Tree,
                    Kind::Bush => T::Bush,
                    Kind::Rock if outcrops.contains(e) => T::Ore,
                    Kind::Rock => T::Rock,
                };
                (tf.translation, k)
            });
            let n = if k == T::Tree { (q - center).with_y(0.0) } else { q - center };
            crate::viewmodel::AimHit { kind: k, point: Some(q), normal: Some(n.normalize_or(-dir)) }
        }
        None => crate::viewmodel::AimHit::default(),
    };
    *aim_hit = fresh;
}

/// /near palm|rock|bush|big — встать в 1,3 м перед ближайшим таким объектом лицом к нему (для снимков).
fn near_cmd(
    mut cmds: MessageReader<crate::chat::ChatCommand>,
    mut player: Query<(&mut Player, &mut Transform), Without<Solid>>,
    solids: Query<(&Solid, &Transform, Option<&Pieces>), Without<Player>>,
    mut changed: MessageWriter<GroundChanged>,
) {
    for crate::chat::ChatCommand(c) in cmds.read() {
        // /near big [м] — к большой глыбе, на заданное расстояние от края ядра.
        let big = c.trim().starts_with("near big");
        let gap = c.split_whitespace().nth(2).and_then(|d| d.parse::<f32>().ok()).unwrap_or(1.3);
        let kind = match c.split_whitespace().collect::<Vec<_>>().as_slice() {
            // /pit x z [ударов] — сразу выкопать яму киркой вниз в точке (для снимков).
            ["pit", x, z, rest @ ..] => {
                if let (Ok(x), Ok(z)) = (x.parse::<f32>(), z.parse::<f32>()) {
                    let n = rest.first().and_then(|n| n.parse::<u32>().ok()).unwrap_or(30);
                    let mut all = Vec::new();
                    for _ in 0..n {
                        let q = Vec3::new(x, terrain::surface_y(x, z) - 0.1, z);
                        for c in dig(q, DigShape::Ball, f32::MIN).1 {
                            if !all.contains(&c) {
                                all.push(c);
                            }
                        }
                    }
                    changed.write(GroundChanged(all));
                }
                continue;
            }
            ["turn", deg] => {
                if let (Ok((mut p, mut ptf)), Ok(d)) = (player.single_mut(), deg.parse::<f32>()) {
                    p.yaw += d.to_radians();
                    ptf.rotation = Quat::from_rotation_y(p.yaw);
                }
                continue;
            }
            ["pitch", deg] => {
                if let (Ok((mut p, _)), Ok(d)) = (player.single_mut(), deg.parse::<f32>()) {
                    p.pitch = d.to_radians();
                }
                continue;
            }
            ["near", "palm"] => Kind::Palm,
            ["near", "rock"] => Kind::Rock,
            ["near", "bush"] => Kind::Bush,
            ["near", "big", ..] => Kind::Rock,
            _ => continue,
        };
        let Ok((mut p, mut ptf)) = player.single_mut() else {
            continue;
        };
        let here = ptf.translation;
        let Some((sd, tf, _)) = solids
            .iter()
            .filter(|(sd, tf, pc)| sd.kind == kind && tf.translation.y > WATER_Y + 0.3 && (!big || pc.is_some()))
            .min_by(|a, b| a.1.translation.distance(here).total_cmp(&b.1.translation.distance(here)))
        else {
            continue;
        };
        let away = (here - tf.translation).with_y(0.0).normalize_or(Vec3::Z);
        let r = match sd.body {
            Body::Ellipsoid { radii, .. } => radii.x.max(radii.z),
            _ => 0.25,
        };
        let at = tf.translation + away * (r + if big { gap } else { 1.3 });
        ptf.translation = Vec3::new(at.x, terrain::surface_y(at.x, at.z) + 0.05, at.z);
        p.velocity = Vec3::ZERO;
        p.yaw = away.x.atan2(away.z);
        p.pitch = if kind == Kind::Palm { 0.0 } else { -0.45 };
        ptf.rotation = Quat::from_rotation_y(p.yaw);
    }
}

/// Докуда коса достаёт до травы по лучу взгляда, м.
const MOW_REACH: f32 = 3.6;

/// Где луч взгляда впервые уходит под землю (не дальше `reach`).
pub(crate) fn ground_point(origin: Vec3, dir: Vec3, reach: f32) -> Option<Vec3> {
    let mut t = 0.2;
    while t <= reach {
        let q = origin + dir * t;
        if q.y < terrain::surface_y(q.x, q.z) {
            return Some(q);
        }
        t += 0.05;
    }
    None
}

use crate::world::terrain::Ground;

/// Копает яму у точки `q`. Возвращает объём, вынутый самим ударом (без осыпи), и задетые чанки.
/// `floor` — ниже этой высоты не копать (копая вперёд, не уходим под ноги; `f32::MIN` — без предела).
pub fn dig(q: Vec3, shape: DigShape, floor: f32) -> (f32, Vec<IVec2>) {
    let mut total = 0.0;
    let mut chunks = Vec::new();
    match shape {
        DigShape::Ball => {
            // Узкая ямка: шар радиусом 1,1 м с центром на 0,5 м выше точки удара — копает только
            // там, куда смотришь. Удар в стенку срезает её край до высоты удара, а не обрушивает
            // кромку ямы: копая вперёд, идёшь траншеей вперёд, а не роешь воронку.
            let r = 1.1;
            let c = q + Vec3::Y * 0.5;
            for z in (c.z - r).floor() as i32..=(c.z + r).ceil() as i32 {
                for x in (c.x - r).floor() as i32..=(c.x + r).ceil() as i32 {
                    let d2 = (x as f32 - c.x).powi(2) + (z as f32 - c.z).powi(2);
                    if d2 >= r * r {
                        continue;
                    }
                    let to = (c.y - (r * r - d2).sqrt()).max(floor);
                    let dug = terrain::dig_node(x, z, to);
                    if dug > 0.0 {
                        total += dug;
                        chunks_of_node(x, z, &mut chunks);
                    }
                }
            }
        }
        DigShape::Square => {
            // Ближайшие 2x2 узла опускаются на одну ровную высоту на полметра ниже самого низкого.
            let (x0, z0) = (q.x.floor() as i32, q.z.floor() as i32);
            let nodes = [(x0, z0), (x0 + 1, z0), (x0, z0 + 1), (x0 + 1, z0 + 1)];
            let low = nodes
                .iter()
                .map(|&(x, z)| terrain::node_height(x, z))
                .fold(f32::MAX, f32::min);
            for (x, z) in nodes {
                let dug = terrain::dig_node(x, z, (low - 0.5).max(floor));
                if dug > 0.0 {
                    total += dug;
                    chunks_of_node(x, z, &mut chunks);
                }
            }
        }
    }
    // Стенки не бывают отвесными: всё, что круче откоса, осыпается кругом.
    // Осыпь падает в яму, поэтому в добычу не идёт (раньше шла — отсюда «1025 камней за два удара»).
    slump(q, &mut chunks);
    (total, chunks)
}

/// Перепад высоты между соседними узлами (на 1 м), круче которого выкопанная стенка осыпается.
/// Крутые стенки (около 56°): глубокая яма остаётся узкой, а не расползается воронкой.
const SLUMP_STEP: f32 = 3.0;
/// На сколько осыпь мельче соседа с каждым метром от ямы.
const SLUMP_FADE: f32 = 1.5;
/// Как далеко от удара может осыпаться (м).
const SLUMP_RADIUS: i32 = 14;

/// Осыпание: узел рядом с выкопанным не может быть выше соседа больше чем на `SLUMP_STEP`
/// (по диагонали — в √2 раз больше). Так яма растёт ровной круглой воронкой, а не шахтой.
/// Смотрим только на выкопанных соседей: природные склоны и скалы не трогаем.
fn slump(q: Vec3, chunks: &mut Vec<IVec2>) -> f32 {
    let (cx, cz) = (q.x.round() as i32, q.z.round() as i32);
    let mut total = 0.0;
    for _ in 0..16 {
        let mut changed = false;
        for z in cz - SLUMP_RADIUS..=cz + SLUMP_RADIUS {
            for x in cx - SLUMP_RADIUS..=cx + SLUMP_RADIUS {
                if (x - cx).pow(2) + (z - cz).pow(2) > SLUMP_RADIUS * SLUMP_RADIUS {
                    continue;
                }
                let h = terrain::node_height(x, z);
                let mut limit = f32::MAX;
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                    let (nx, nz) = (x + dx, z + dz);
                    if terrain::dug_depth(nx, nz) <= 0.0 {
                        continue;
                    }
                    let k = if dx != 0 && dz != 0 { std::f32::consts::SQRT_2 } else { 1.0 };
                    // Не круче откоса, но и не глубже соседа (от природной высоты): с каждым шагом
                    // от ямы осыпь мельче, и склон холма не съезжает целиком.
                    let slope = terrain::node_height(nx, nz) + SLUMP_STEP * k;
                    let shallower = terrain::natural_height(x, z) - (terrain::dug_depth(nx, nz) - SLUMP_FADE * k);
                    limit = limit.min(slope.max(shallower));
                }
                if h > limit + 0.01 {
                    let d = terrain::dig_node(x, z, limit);
                    if d > 0.0 {
                        total += d;
                        changed = true;
                        chunks_of_node(x, z, chunks);
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    total
}

/// Где крестик на шаге `step`: по спирали вокруг ствола, то выше, то ниже,
/// но всегда с той стороны, откуда игрок ударил впервые.
/// У камня `height` — наклон над горизонтом (радианы), точка ищется на настоящих гранях меша.
fn mark_pos(
    body: &Body,
    tf: &Transform,
    mesh: Option<&Mesh>,
    base_angle: f32,
    base_height: f32,
    step: u32,
) -> Vec3 {
    let base = tf.translation;
    let k = step as f32;
    let swing = if matches!(body, Body::Ellipsoid { .. }) { 0.45 } else { 0.75 };
    let angle = base_angle + (k * 2.1).sin() * swing;
    if let Body::Ellipsoid { radii, .. } = *body {
        let elev = (base_height + (k * 1.3).cos() * 0.3 - 0.1).clamp(0.25, 1.0);
        let world = Vec3::new(angle.cos() * elev.cos(), elev.sin(), angle.sin() * elev.cos());
        if let Some(p) = mesh.and_then(|m| mesh_surface(m, tf, world)) {
            return p;
        }
        let local = tf.rotation.inverse() * world;
        let p = local / (local / radii).length();
        return base + tf.rotation * p;
    }
    let height = (base_height + (k * 1.3).cos() * 0.35 - 0.1).max(0.35);
    let (c, r) = body
        .trunk_at(base, base.y + height)
        .unwrap_or((base + Vec3::Y * height, 0.2));
    c + Vec3::new(angle.cos(), 0.0, angle.sin()) * (r + 0.015)
}

/// Начальная «высота» крестика для `mark_pos` по месту первого удара.
fn mark_height(body: &Body, tf: &Transform, q: Vec3) -> f32 {
    match *body {
        Body::Ellipsoid { .. } => {
            let d = q - tf.translation;
            d.y.atan2(d.xz().length()).clamp(0.2, 0.9)
        }
        _ => (q.y - tf.translation.y).clamp(0.5, 2.2),
    }
}

/// Точка на гранях меша, куда упирается луч снаружи к центру объекта по направлению `dir`.
fn mesh_surface(mesh: &Mesh, tf: &Transform, dir: Vec3) -> Option<Vec3> {
    mesh_ray(mesh, tf, tf.translation + dir * 50.0, -dir).map(|(p, _)| p)
}

/// Первое пересечение луча (мировые координаты) с гранями меша: точка и нормаль грани.
fn mesh_ray(mesh: &Mesh, tf: &Transform, origin: Vec3, dir: Vec3) -> Option<(Vec3, Vec3)> {
    use bevy::mesh::{Indices, VertexAttributeValues};
    let VertexAttributeValues::Float32x3(pos) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)? else {
        return None;
    };
    let aff = tf.compute_affine();
    let inv = aff.inverse();
    let o = inv.transform_point3(origin);
    let d = inv.transform_vector3(dir).normalize();
    let tri: Vec<usize> = match mesh.indices() {
        Some(Indices::U32(v)) => v.iter().map(|&i| i as usize).collect(),
        Some(Indices::U16(v)) => v.iter().map(|&i| i as usize).collect(),
        None => (0..pos.len()).collect(),
    };
    let mut best: Option<(f32, Vec3)> = None;
    for t in tri.as_chunks::<3>().0 {
        let (a, b, c) = (Vec3::from(pos[t[0]]), Vec3::from(pos[t[1]]), Vec3::from(pos[t[2]]));
        // Мёллер — Трумбор.
        let (e1, e2) = (b - a, c - a);
        let p = d.cross(e2);
        let det = e1.dot(p);
        if det.abs() < 1e-7 {
            continue;
        }
        let s = o - a;
        let u = s.dot(p) / det;
        let q = s.cross(e1);
        let v = d.dot(q) / det;
        let dist = e2.dot(q) / det;
        if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && dist > 0.0 && best.is_none_or(|b| dist < b.0) {
            best = Some((dist, e1.cross(e2)));
        }
    }
    best.map(|(t, n)| {
        let mut n = inv.matrix3.transpose().mul_vec3(n).normalize_or(Vec3::Y);
        if n.dot(dir) > 0.0 {
            n = -n;
        }
        (aff.transform_point3(o + d * t), n)
    })
}

/// Крестик на камне: луч от глаз игрока в точку рядом с `anchor` (по спирали шага `step`).
/// Так крестик всегда на видимой грани и никогда не уходит под землю или в щель между кусками.
fn rock_mark(
    mesh: &Mesh,
    tf: &Transform,
    radii: Vec3,
    eye: Vec3,
    anchor: Vec3,
    step: u32,
) -> Option<(Vec3, Vec3)> {
    let fwd = (anchor - eye).normalize_or(Vec3::NEG_Z);
    let right = fwd.cross(Vec3::Y).normalize_or(Vec3::X);
    let up = right.cross(fwd);
    let size = (radii.min_element() * 0.5).clamp(0.18, 0.45);
    for i in 0..16 {
        let a = step as f32 * 2.4 + i as f32 * 0.9;
        // Первый крестик прямо в месте удара, следующие — по кругу рядом.
        let rad = if step <= 1 && i == 0 {
            0.0
        } else {
            size * (0.7 + 0.08 * i as f32)
        };
        let aim = anchor + (right * a.cos() + up * a.sin() * 0.8) * rad;
        if let Some((p, n)) = mesh_ray(mesh, tf, eye, (aim - eye).normalize_or(fwd))
            && p.y > terrain::surface_y(p.x, p.z) + 0.12
            && n.dot(fwd) < -0.15
            && p.distance(anchor) < size * 2.5
        {
            return Some((p, n));
        }
    }
    None
}

fn cross_transform(body: &Body, tf: &Transform, pos: Vec3, normal: Option<Vec3>) -> Transform {
    let base = tf.translation;
    let out = if let Some(n) = normal {
        // На камне крестик лежит на грани, чуть над ней.
        n
    } else if matches!(body, Body::Ellipsoid { .. }) {
        (pos - base).normalize_or(Vec3::Y)
    } else {
        let c = body.trunk_at(base, pos.y).map(|(c, _)| c).unwrap_or(base);
        (pos - c).with_y(0.0).normalize_or(Vec3::X)
    };
    let up = if out.y.abs() > 0.95 { Vec3::Z } else { Vec3::Y };
    // Поверх трещин, но вплотную к поверхности: как нарисованный.
    let lift = if matches!(body, Body::Ellipsoid { .. }) { 0.012 } else { 0.0 };
    // Крестик лежит на поверхности: его плоскость поперёк направления наружу.
    Transform::from_translation(pos + out * lift).looking_to(-out, up)
}

type CrossQuery<'w, 's> = Query<
    'w,
    's,
    (&'static mut Transform, &'static mut Mesh3d),
    (With<Cross>, Without<Solid>, Without<Player>),
>;

/// Радиус изгиба крестика: на стволе — по стволу, на камне плоский.
fn cross_bend(body: &Body, tf: &Transform, pos: Vec3) -> Option<f32> {
    body.trunk_at(tf.translation, pos.y).map(|(_, r)| r + 0.015)
}

/// Крестик на стволе в осях дерева `tf` (в покое). Качание на ветру — как у коры пальмы
/// (`nature::models::palm`); клён на ветру не качается (его кора без ветра), крестик тоже.
fn trunk_cross(body: &Body, tf: &Transform, pos: Vec3) -> Mesh {
    let base = tf.translation;
    let sway = |p: Vec3| match *body {
        Body::Trunk { height, rings, .. } if rings > 0.0 && height > 0.0 => {
            crate::nature::models::PALM_TOP_SWAY * ((p.y - base.y) / height).clamp(0.0, 1.0).powi(2)
        }
        _ => 0.0,
    };
    let at = cross_transform(body, tf, pos, None);
    marks::trunk_decal(marks::CROSS_SIZE, cross_bend(body, tf, pos), &at, tf, sway)
}

/// Поставить крестик при первом ударе или передвинуть при попадании в него.
#[allow(clippy::too_many_arguments)]
fn update_mark(
    commands: &mut Commands,
    assets: &mut MarkAssets,
    meshes: &mut Assets<Mesh>,
    crosses: &mut CrossQuery,
    e: Entity,
    sd: &Solid,
    tf: &Transform,
    mark: Option<Mut<Marked>>,
    mesh: Option<&Mesh>,
    bonus: bool,
    origin: Vec3,
    q: Vec3,
    now: f32,
) {
    // Камень: точка на видимой грани по лучу от глаз (см. `rock_mark`).
    let rock = |anchor: Vec3, step: u32| -> Option<(Vec3, Vec3)> {
        let (Body::Ellipsoid { radii, .. }, Some(mesh)) = (sd.body, mesh) else {
            return None;
        };
        rock_mark(mesh, tf, radii, origin, anchor, step)
    };
    let is_rock = matches!(sd.body, Body::Ellipsoid { .. });
    match mark {
        Some(mut m) => {
            if bonus {
                m.step += 1;
                let (pos, normal) = if is_rock {
                    match rock(m.anchor, m.step) {
                        Some((p, n)) => (p, Some(n)),
                        None => return,
                    }
                } else {
                    (mark_pos(&sd.body, tf, mesh, m.base_angle, m.base_height, m.step), None)
                };
                m.pos = pos;
                if let Ok((mut ctf, mut cmesh)) = crosses.get_mut(m.cross) {
                    *ctf = Transform::IDENTITY;
                    if let (true, Some(mesh), Some(n)) = (is_rock, mesh, normal) {
                        cmesh.0 = meshes.add(marks::project(mesh, tf, m.pos, n, marks::CROSS_SIZE, 0.0));
                    } else {
                        cmesh.0 = meshes.add(trunk_cross(&sd.body, tf, m.pos));
                    }
                }
            }
        }
        None => {
            // Первый удар: крестик рядом с местом удара, лицом к игроку.
            let to_player = (origin - tf.translation).xz();
            let base_angle = to_player.y.atan2(to_player.x);
            let base_height = mark_height(&sd.body, tf, q);
            let mut anchor = q;
            let (pos, normal) = if is_rock {
                let dir = (q - origin).normalize_or(Vec3::NEG_Z);
                if let Some((p, _)) = mesh.and_then(|m| mesh_ray(m, tf, origin, dir)) {
                    anchor = p;
                }
                match rock(anchor, 1) {
                    Some((p, n)) => (p, Some(n)),
                    None => return,
                }
            } else {
                (mark_pos(&sd.body, tf, mesh, base_angle, base_height, 1), None)
            };
            // На камне крестик проецируется на грани и висит на камне (ложится и на углы).
            // На стволе — наклейка в осях дерева с шейдером ветра: качается вместе с корой.
            let cross = match (is_rock, mesh, normal) {
                (true, Some(mesh), Some(n)) => commands.spawn((
                    Mesh3d(meshes.add(marks::project(mesh, tf, pos, n, marks::CROSS_SIZE, 0.0))),
                    MeshMaterial3d(assets.cross.clone()),
                    Cross { born: now, pop: true },
                )),
                _ => commands.spawn((
                    Mesh3d(meshes.add(trunk_cross(&sd.body, tf, pos))),
                    MeshMaterial3d(assets.cross_sway.clone()),
                    Cross { born: now, pop: false },
                )),
            }
            .insert((bevy::light::NotShadowCaster, Transform::IDENTITY))
            .id();
            commands.entity(e).add_child(cross);
            commands.entity(e).insert(Marked {
                cross,
                base_angle,
                base_height,
                step: 1,
                pos,
                anchor,
            });
        }
    }
}

/// Срубленная пальма разлетается: щепки по всему стволу, листья и орехи сверху.
fn fell_palm(
    commands: &mut Commands,
    debris: &mut DebrisAssets,
    materials: &mut Assets<StandardMaterial>,
    rng: &mut Rng,
    tf: &Transform,
    sd: &Solid,
    dir: Vec3,
) {
    let Body::Trunk { lean, height, .. } = sd.body else {
        return;
    };
    let push = Vec3::new(dir.x, 0.0, dir.z).normalize_or_zero() * 1.5;
    for i in 0..8 {
        let s = (i as f32 + 0.5) / 8.0;
        let at = tf.translation + lean * s * s + Vec3::Y * height * s;
        debris.burst(
            commands,
            materials,
            rng,
            Burst {
                at,
                spread: Vec3::new(0.15, height / 16.0, 0.15),
                count: 4,
                colors: vec![[0.66, 0.52, 0.34], [0.56, 0.43, 0.27], [0.45, 0.33, 0.20]],
                size: (0.12, 0.26),
                speed: 2.5,
                up: 1.5,
                push,
                life: 3.0,
            },
        );
    }
    debris.burst(
        commands,
        materials,
        rng,
        Burst {
            at: tf.translation + lean + Vec3::Y * height,
            spread: Vec3::new(1.2, 0.3, 1.2),
            count: 26,
            colors: if sd.color == crate::nature::MAPLE_COLOR {
                vec![[0.98, 0.60, 0.18], [0.86, 0.38, 0.10], [0.60, 0.21, 0.07]]
            } else {
                vec![
                [0.30, 0.62, 0.24],
                [0.22, 0.48, 0.18],
                [0.46, 0.74, 0.30],
                [0.50, 0.34, 0.16],
            ]
            },
            size: (0.12, 0.28),
            speed: 3.5,
            up: 2.0,
            push,
            life: 3.2,
        },
    );
}

fn remove_solid(
    commands: &mut Commands,
    obstacles: &mut Obstacles,
    e: Entity,
    sd: &Solid,
    tf: &Transform,
) {
    if let Some(id) = sd.obstacle {
        obstacles.remove(id, tf.translation.xz());
    }
    commands.entity(e).despawn();
}

fn wobble(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(Entity, &mut Wobble, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (e, mut w, mut tf) in &mut q {
        w.t += dt;
        let k = (-w.t * 7.0).exp() * (w.t * 28.0).sin() * w.strength;
        tf.rotation = Quat::from_axis_angle(w.axis, k) * w.rest;
        if w.t > 0.8 {
            tf.rotation = w.rest;
            commands.entity(e).remove::<Wobble>();
        }
    }
}

/// Крестик появляется с «пружинкой» и слегка пульсирует, чтобы его было видно.
fn pulse_cross(time: Res<Time>, mut q: Query<(&Cross, &mut Transform)>) {
    let now = time.elapsed_secs();
    for (c, mut tf) in &mut q {
        if !c.pop {
            continue;
        }
        let age = now - c.born;
        let pop = if age < 0.25 {
            let t = age / 0.25;
            t * (1.0 + 0.4 * (t * std::f32::consts::PI).sin())
        } else {
            1.0
        };
        // Только «шлёп» при появлении: дальше крестик лежит на коре как краска.
        tf.scale = Vec3::splat(pop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Рельеф копания общий на весь процесс: тесты копания идут по очереди.
    static DIG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn digging_lowers_ground_and_stops_at_limit() {
        let _seed = terrain::lock_seed(0);
        let _lock = DIG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        terrain::reset_dig();
        let (x, z) = (40.5, 40.5);
        let before = terrain::surface_y(x, z);
        let q = Vec3::new(x, before, z);
        let (amount, chunks) = dig(q, DigShape::Ball, f32::MIN);
        assert!(amount > 0.0);
        assert!(!chunks.is_empty());
        assert!(terrain::surface_y(x, z) < before - 0.3);
        for _ in 0..40 {
            let y = terrain::surface_y(x, z);
            dig(Vec3::new(x, y, z), DigShape::Square, f32::MIN);
        }
        let natural = terrain::natural_height(40, 40);
        let deepest = terrain::node_height(40, 40);
        assert!(natural - deepest <= terrain::MAX_DIG + 1e-3);
        terrain::reset_dig();
        assert!((terrain::surface_y(x, z) - before).abs() < 1e-4);
    }

    /// Коренная порода, вариант «а»: над шахтой яма с поверхности доходит до её камня и
    /// открывается в него (рельефа нет, пол — камень шахты); вне шахты дно на `MAX_DIG`.
    #[test]
    fn pit_over_mine_opens_into_mine_rock() {
        let _seed = terrain::lock_seed(0);
        let _vol = crate::camp::mine::volume_lock();
        let _lock = DIG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        crate::camp::mine::set_volume(crate::camp::mine::generate(&crate::camp::mine::plan(0)));
        terrain::reset_dig();
        // Суша над шахтой, подальше от лагеря (там копать нельзя).
        let (x, z) = (-29.9, 15.1);
        let (nx, nz) = (-30, 15);
        assert!(crate::camp::mine::over_mine(nx, nz), "точка должна быть над шахтой");
        assert!(terrain::max_dig(nx, nz) > terrain::MAX_DIG);
        for _ in 0..60 {
            let y = terrain::surface_y(x, z) - 0.1;
            dig(Vec3::new(x, y, z), DigShape::Square, f32::MIN);
            if crate::camp::mine::open_cell(nx, nz) {
                break;
            }
        }
        assert!(crate::camp::mine::open_cell(nx, nz), "яма должна открыться в шахту");
        let floor = terrain::surface_y(x, z);
        assert!(floor < crate::camp::mine::MINE_TOP - 0.5, "пол открытой клетки — камень шахты, а не рельеф: {floor}");
        assert!(!crate::camp::mine::solid(Vec3::new(x, crate::camp::mine::MINE_TOP - 0.3, z)), "верх шахты под ямой — воздух");
        assert!(crate::camp::mine::solid(Vec3::new(x, floor - 0.5, z)), "ниже — камень, его копает кирка");
        terrain::reset_dig();
        assert!(!crate::camp::mine::open_cell(nx, nz));
        // Вне шахты — прежнее дно.
        assert!(!crate::camp::mine::over_mine(40, 40));
        assert_eq!(terrain::max_dig(40, 40), terrain::MAX_DIG);
    }

    #[test]
    fn deep_pit_has_no_vertical_walls() {
        let _seed = terrain::lock_seed(0);
        let _lock = DIG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (x, z) = (37.0, -52.0);
        terrain::reset_dig();
        for _ in 0..30 {
            let y = terrain::surface_y(x, z) - 0.1;
            dig(Vec3::new(x, y, z), DigShape::Ball, f32::MIN);
        }
        let (cx, cz) = (x as i32, z as i32);
        assert!(terrain::dug_depth(cx, cz) > 2.0, "яма должна углубиться");
        // Яма узкая: в 5 м от центра земля почти не тронута.
        for (dx, dz) in [(5, 0), (-5, 0), (0, 5), (0, -5)] {
            assert!(terrain::dug_depth(cx + dx, cz + dz) < 0.6, "яма расползлась: {dx},{dz}");
        }
        for zz in cz - 10..=cz + 10 {
            for xx in cx - 10..=cx + 10 {
                if terrain::dug_depth(xx, zz) <= 0.0 && terrain::dug_depth(xx + 1, zz) <= 0.0 {
                    continue;
                }
                let d = (terrain::node_height(xx, zz) - terrain::node_height(xx + 1, zz)).abs();
                let natural = (terrain::natural_height(xx, zz) - terrain::natural_height(xx + 1, zz)).abs();
                assert!(d <= SLUMP_STEP + natural + 0.05, "отвесная стенка {xx},{zz}: {d}");
            }
        }
        terrain::reset_dig();
    }

    #[test]
    fn digging_forward_makes_a_trench_not_a_crater() {
        let _seed = terrain::lock_seed(0);
        let _lock = DIG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Игрок стоит и бьёт лопатой/киркой вперёд-вниз, понемногу шагая к яме.
        terrain::reset_dig();
        let (x, mut z) = (37.0f32, -52.0f32);
        let dir = Vec3::new(0.0, -0.6, -1.0).normalize();
        for i in 0..40 {
            let eye = Vec3::new(x, terrain::surface_y(x, z) + 1.6, z);
            if let Some(q) = ground_point(eye, dir, REACH) {
                dig(q, DigShape::Ball, f32::MIN);
            }
            if i % 4 == 3 {
                z -= 0.5;
            }
        }
        // Поперёк хода в 3 м от оси земля почти не тронута.
        for zz in (z as i32 - 4)..=(-52) {
            for dx in [-3, 3] {
                let d = terrain::dug_depth(x as i32 + dx, zz);
                assert!(d < 0.6, "траншея расползлась вбок: {dx},{zz}: {d}");
            }
        }
        terrain::reset_dig();
    }

    #[test]
    fn mark_stays_on_trunk_surface() {
        let body = Body::Trunk {
            lean: Vec3::new(1.0, 0.0, 0.0),
            height: 7.0,
            r0: 0.24,
            r1: 0.16,
            rings: 8.0,
        };
        let base = Vec3::new(3.0, 10.0, -2.0);
        let tf = Transform::from_translation(base);
        for step in 1..10 {
            let p = mark_pos(&body, &tf, None, 0.7, 1.5, step);
            let (c, r) = body.trunk_at(base, p.y).unwrap();
            let d = (p - c).xz().length();
            assert!((d - r).abs() < 0.03, "шаг {step}: {d} против {r}");
            assert!(p.y > base.y + 0.3 && p.y < base.y + 2.5);
        }
    }

    /// Крестик на стволе висит в осях дерева: повёрнутое и увеличенное дерево переносит его
    /// обратно на кору, а качание на ветру растёт к верхушке, как у коры пальмы.
    #[test]
    fn trunk_cross_follows_tree() {
        use bevy::mesh::VertexAttributeValues as V;
        let body = Body::Trunk { lean: Vec3::new(0.8, 0.0, 0.3), height: 7.0, r0: 0.3, r1: 0.15, rings: 8.0 };
        let base = Vec3::new(3.0, 10.0, -2.0);
        let tf = Transform::from_translation(base).with_rotation(Quat::from_rotation_y(1.1)).with_scale(Vec3::splat(1.3));
        let p = mark_pos(&body, &tf, None, 0.4, 1.4, 1);
        let mesh = trunk_cross(&body, &tf, p);
        let Some(V::Float32x3(ps)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
        let Some(V::Float32x2(sw)) = mesh.attribute(Mesh::ATTRIBUTE_UV_1) else { panic!() };
        let affine = tf.compute_affine();
        let mut centre = Vec3::ZERO;
        for v in ps {
            let w = affine.transform_point3(Vec3::from_array(*v));
            let (c, r) = body.trunk_at(base, w.y).unwrap();
            let d = (w - c).xz().length();
            assert!((d - r).abs() < 0.05, "вершина не на коре: {d} против {r}");
            centre += w / ps.len() as f32;
        }
        assert!(centre.distance(p) < 0.05, "крестик уехал: {centre} против {p}");
        let want = crate::nature::models::PALM_TOP_SWAY * ((p.y - base.y) / 7.0).powi(2);
        assert!(sw.iter().all(|s| (s[0] - want).abs() < 0.01 && s[0] > 0.0));
    }

    #[test]
    fn mark_stays_on_rock_surface() {
        let radii = Vec3::new(1.2, 0.7, 0.9);
        let body = Body::Ellipsoid {
            radii,
            parts: Default::default(),
        };
        let tf = Transform::from_xyz(5.0, 2.0, 1.0).with_rotation(Quat::from_rotation_y(0.8));
        for step in 1..10 {
            let p = mark_pos(&body, &tf, None, 2.0, 0.5, step);
            let local = tf.rotation.inverse() * (p - tf.translation);
            assert!(((local / radii).length() - 1.0).abs() < 1e-3, "шаг {step}");
            assert!(p.y > tf.translation.y);
        }
    }
}
