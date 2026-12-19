//! Облака: большие кучевые облака-башни из слипшихся шаров, как на аниме-фонах референса.
//! Тени голубовато-серые, ступенчатые (toon). Ночью облака становятся сиренево-синими.

use super::{SkyState, linear, mix3, srgb};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;

/// Обычных облаков и ещё столько же добавляется в пасмурную погоду (`weather`).
const CLOUD_COUNT: usize = 26;
const EXTRA: usize = 22;
const DRIFT_SPEED: f32 = 1.4;
/// Облака летают в квадрате чуть больше мира и перескакивают с края на край.
const SPREAD: f32 = 620.0;

/// Облако: при какой облачности начинает расти и когда вырастает целиком.
#[derive(Component)]
pub struct Cloud {
    from: f32,
    full: f32,
}

impl Cloud {
    /// Первые облака видны и в ясный день, остальные обычные — к `NORMAL`, добавочные — к пасмурному.
    fn new(i: usize) -> Self {
        use super::weather::NORMAL;
        if i < 5 {
            return Self { from: -1.0, full: 0.0 };
        }
        let (k, a, b) = if i < CLOUD_COUNT {
            ((i - 5) as f32 / (CLOUD_COUNT - 5) as f32, 0.0, NORMAL - 0.15)
        } else {
            ((i - CLOUD_COUNT) as f32 / EXTRA as f32, NORMAL + 0.1, 0.8)
        };
        let from = a + (b - a) * k;
        Self { from, full: from + 0.13 }
    }

    /// Размер 0..: в пасмурную погоду все облака крупнее.
    fn size(&self, cloudy: f32, overcast: f32) -> f32 {
        super::smoothstep(self.from, self.full, cloudy) * (1.0 + 0.4 * overcast)
    }
}

#[derive(Resource)]
pub struct CloudMaterial(Handle<StandardMaterial>);

/// Простой генератор случайных чисел, чтобы облака были одинаковыми при каждом запуске.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1))
    }
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}

/// Четыре ступени как на аниме-фонах референса: белый верх, светлый и средний
/// голубовато-серый, мягкая серо-синяя тень снизу (не тёмно-синяя).
fn toon_color(light: f32) -> [f32; 3] {
    if light > 0.35 {
        [1.0, 1.0, 1.0]
    } else if light > 0.12 {
        [0.88, 0.92, 0.98]
    } else if light > -0.12 {
        [0.72, 0.79, 0.91]
    } else {
        [0.58, 0.65, 0.82]
    }
}

/// Позиции, нормали и цвета собираемого меша облака.
type CloudBuf = (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 4]>);

/// Один шар облака: вершины чуть неровные, дно плоское, каждый треугольник одного цвета.
fn puff(rng: &mut Rng, ball: (&[[f32; 3]], &[u32]), c: Vec3, r: f32, height: f32, out: &mut CloudBuf) {
    let light_dir = Vec3::new(0.35, 1.0, 0.25).normalize();
    let verts: Vec<(Vec3, Vec3)> = ball
        .0
        .iter()
        .map(|p| {
            let n = Vec3::from_array(*p).normalize();
            let mut v = c + n * r * rng.range(0.92, 1.08);
            // Плоское дно, как у настоящих кучевых облаков.
            if v.y < 0.0 {
                v.y *= 0.1;
            }
            (v, n)
        })
        .collect();
    for tri in ball.1.as_chunks::<3>().0 {
        let (a, b, d) = (verts[tri[0] as usize], verts[tri[1] as usize], verts[tri[2] as usize]);
        let n = (a.1 + b.1 + d.1).normalize();
        let mid_y = (a.0.y + b.0.y + d.0.y) / 3.0;
        // Низ облака в тени, верх на солнце.
        let height_k = (mid_y / height).clamp(0.0, 1.0);
        let light = n.dot(light_dir) * 0.6 + height_k * 0.8 - 0.35;
        let color = linear(toon_color(light));
        for (v, vn) in [a, b, d] {
            out.0.push(v.to_array());
            out.1.push(vn.to_array());
            out.2.push(color);
        }
    }
}

/// Большое кучевое облако-башня: крупные шары в основании и в столбе, по их верху —
/// мелкие «клубы», чтобы край был кудрявым, как на аниме-фонах.
fn cloud_mesh(rng: &mut Rng, ball: &Mesh, small: &Mesh) -> Mesh {
    let data = |m: &Mesh| -> (Vec<[f32; 3]>, Vec<u32>) {
        let Some(VertexAttributeValues::Float32x3(pos)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else {
            panic!("у шара нет позиций");
        };
        let idx = m.indices().map(|i| i.iter().map(|v| v as u32).collect()).unwrap_or_default();
        (pos.clone(), idx)
    };
    let (big_pos, big_idx) = data(ball);
    let (small_pos, small_idx) = data(small);

    let width = rng.range(70.0, 150.0);
    // Высота башни: иногда низкое широкое облако, иногда высокая «наковальня».
    let tall = rng.range(0.35, 0.9);
    let height = width * tall;
    let mut out = (Vec::new(), Vec::new(), Vec::new());
    let mut bigs = Vec::new();
    for _ in 0..rng.range(9.0, 15.0) as usize {
        let u = rng.range(-1.0, 1.0);
        let center_k = 1.0 - u.abs();
        let r = width * (0.09 + 0.14 * center_k) * rng.range(0.8, 1.2);
        let c = Vec3::new(
            u * width * 0.5,
            r * 0.3 + center_k * center_k * height * rng.range(0.5, 1.0),
            rng.range(-0.3, 0.3) * width * 0.45,
        );
        puff(rng, (&big_pos, &big_idx), c, r, height, &mut out);
        bigs.push((c, r));
    }
    // Мелкие клубы по верху и бокам больших шаров.
    for &(c, r) in &bigs {
        for _ in 0..rng.range(2.0, 5.0) as usize {
            let dir = Vec3::new(rng.range(-1.0, 1.0), rng.range(0.1, 1.0), rng.range(-1.0, 1.0))
                .normalize_or(Vec3::Y);
            let sr = r * rng.range(0.3, 0.5);
            puff(rng, (&small_pos, &small_idx), c + dir * r * 0.85, sr, height, &mut out);
        }
    }
    let (positions, normals, colors) = out;

    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
}

pub fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let ball = Sphere::new(1.0).mesh().ico(2).expect("икосфера");
    let small = Sphere::new(1.0).mesh().ico(1).expect("икосфера");
    let material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        unlit: true,
        fog_enabled: false,
        ..default()
    });
    let mut rng = Rng::new(2026);
    for i in 0..CLOUD_COUNT + EXTRA {
        let mesh = cloud_mesh(&mut rng, &ball, &small);
        let pos = Vec3::new(
            rng.range(-SPREAD, SPREAD),
            rng.range(60.0, 120.0),
            rng.range(-SPREAD, SPREAD),
        );
        let yaw = rng.range(-0.4, 0.4);
        // Рамка своя: материал облаков меняется каждый кадр, и Bevy каждый раз мерил бы их заново по вершинам.
        let frame = bevy::camera::primitives::MeshAabb::get_aabb(&mesh).unwrap_or_default();
        commands.spawn((
            Cloud::new(i),
            (frame, bevy::camera::visibility::NoAutoAabb),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material.clone()),
            Transform::from_translation(pos).with_rotation(Quat::from_rotation_y(yaw)),
            bevy::light::NotShadowCaster,
        ));
    }
    commands.insert_resource(CloudMaterial(material));
}

#[allow(clippy::too_many_arguments)]
pub fn update(
    time: Res<Time>,
    state: Res<SkyState>,
    material: Res<CloudMaterial>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut clouds: Query<(&Cloud, &mut Transform, &mut Visibility)>,
    weather: Res<super::weather::Weather>,
    cam: Query<&GlobalTransform, With<crate::player::PlayerCamera>>,
    dust: Res<super::SkyTint>,
) {
    let dx = DRIFT_SPEED * time.delta_secs();
    // Облака держатся квадратом вокруг игрока: мир 4 км, по всему его не хватило бы.
    let at = cam.single().map(|t| t.translation().xz()).unwrap_or(Vec2::ZERO);
    for (cloud, mut tf, mut vis) in &mut clouds {
        let size = cloud.size(weather.cloudy, state.overcast);
        vis.set_if_neq(if size > 0.02 { Visibility::Inherited } else { Visibility::Hidden });
        tf.scale = Vec3::splat(size.max(0.02));
        tf.translation.x += dx;
        let rel = tf.translation.xz() - at;
        if rel.x > SPREAD {
            tf.translation.x -= SPREAD * 2.0;
        } else if rel.x < -SPREAD {
            tf.translation.x += SPREAD * 2.0;
        }
        if rel.y > SPREAD {
            tf.translation.z -= SPREAD * 2.0;
        } else if rel.y < -SPREAD {
            tf.translation.z += SPREAD * 2.0;
        }
    }

    // Днём белые, на закате розоватые, ночью сиренево-синие.
    let night = [0.24, 0.29, 0.50];
    let day = [1.0, 1.0, 1.0];
    let sunset = [1.0, 0.80, 0.70];
    let tint = mix3(mix3(night, day, state.day), sunset, state.sunset * 0.6);
    // Пасмурные облака серее: света сквозь них меньше.
    let grey = [tint[0] * 0.80, tint[1] * 0.82, tint[2] * 0.90];
    let tint = mix3(tint, grey, state.overcast);
    // В пыльном небе Дюн облака желтоватые и тусклее.
    let dusty = [tint[0] * 0.92, tint[1] * 0.84, tint[2] * 0.62];
    let tint = mix3(tint, dusty, dust.amount);
    // Меньшей разницы не видно, а каждая правка материала заново проверяет все облака.
    let (want, now) = (srgb(tint).to_srgba(), materials.get(&material.0).map(|m| m.base_color.to_srgba()));
    let same = now.is_some_and(|n| (n.red - want.red).abs().max((n.green - want.green).abs()).max((n.blue - want.blue).abs()) < 0.002);
    if !same && let Some(mut m) = materials.get_mut(&material.0) {
        m.base_color = want.into();
    }
}
