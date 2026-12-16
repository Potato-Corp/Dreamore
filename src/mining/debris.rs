//! Обломки: кубики-воксели, которые разлетаются от ударов, падают и пропадают.
//! На суше прыгают по земле, в воде медленно тонут и тают на дне.

use crate::water::WATER_Y;
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

#[derive(Component)]
pub struct Debris {
    vel: Vec3,
    spin: Vec3,
    age: f32,
    life: f32,
    size: f32,
    /// Сколько секунд лежит на земле.
    rest: f32,
    /// Искра: тонкая черта вдоль полёта, гаснет сразу (а не последние полсекунды).
    streak: bool,
    /// Лёгкое (опилки, пыль, листья): сопротивление воздуха, падает медленно и кружится.
    drag: f32,
}

/// Один кубик на всех и материалы по цветам (создаются по первому запросу).
#[derive(Resource)]
pub struct DebrisAssets {
    cube: Handle<Mesh>,
    mats: HashMap<[u8; 3], Handle<StandardMaterial>>,
    /// Светящиеся материалы искр (создаются при первой искре).
    sparks: Vec<Handle<StandardMaterial>>,
}

impl FromWorld for DebrisAssets {
    fn from_world(world: &mut World) -> Self {
        let cube = world
            .resource_mut::<Assets<Mesh>>()
            .add(Cuboid::from_length(1.0));
        Self {
            cube,
            mats: HashMap::default(),
            sparks: Vec::new(),
        }
    }
}

/// Чем и куда сыпать обломки.
pub struct Burst {
    pub at: Vec3,
    /// Разброс точек появления вокруг `at`.
    pub spread: Vec3,
    pub count: usize,
    /// Цвета (sRGB), берутся по очереди случайно.
    pub colors: Vec<[f32; 3]>,
    pub size: (f32, f32),
    /// Скорость разлёта и подброс вверх.
    pub speed: f32,
    pub up: f32,
    /// Преимущественное направление (например, к игроку).
    pub push: Vec3,
    pub life: f32,
}

pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
    pub fn sym(&mut self) -> f32 {
        self.range(-1.0, 1.0)
    }
}

impl DebrisAssets {
    fn material(
        &mut self,
        mats: &mut Assets<StandardMaterial>,
        c: [f32; 3],
    ) -> Handle<StandardMaterial> {
        let key = c.map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8);
        self.mats
            .entry(key)
            .or_insert_with(|| {
                mats.add(StandardMaterial {
                    base_color: Color::srgb(c[0], c[1], c[2]),
                    perceptual_roughness: 0.9,
                    reflectance: 0.05,
                    ..default()
                })
            })
            .clone()
    }

    /// Пиксельные искры от удара киркой по камню: мелкие светящиеся квадратики,
    /// быстро разлетаются от точки удара навстречу игроку и гаснут за доли секунды.
    pub fn sparks(
        &mut self,
        commands: &mut Commands,
        mats: &mut Assets<StandardMaterial>,
        rng: &mut Rng,
        at: Vec3,
        toward: Vec3,
        count: usize,
    ) {
        if self.sparks.is_empty() {
            // Без освещения и без лишнего свечения: так цвет не выгорает в белый.
            // Раскалённые крошки: почти белые, бледно-жёлтые и оранжевые (без «лимонадной» желтизны).
            for c in [[1.0, 0.96, 0.86], [1.0, 0.82, 0.52], [1.0, 0.62, 0.30]] {
                self.sparks.push(mats.add(StandardMaterial {
                    base_color: Color::srgb(c[0], c[1], c[2]),
                    unlit: true, alpha_mode: AlphaMode::Blend,
                    ..default()
                }));
            }
        }
        for _ in 0..count {
            // В стороны и вверх веером, к игроку лишь чуть-чуть: иначе пролетают мимо камеры за миг.
            let side = toward.cross(Vec3::Y).normalize_or(Vec3::X);
            let dir = (toward * 0.5 + side * rng.sym() * 1.1 + Vec3::Y * rng.range(0.1, 0.9)).normalize_or(Vec3::Y);
            let size = rng.range(0.012, 0.02);
            let mat = self.sparks[(rng.next() * self.sparks.len() as f32) as usize % self.sparks.len()].clone();
            commands.spawn((
                Debris {
                    vel: dir * rng.range(4.0, 7.0),
                    spin: Vec3::ZERO,
                    age: 0.0,
                    life: rng.range(0.12, 0.28),
                    size,
                    rest: 0.0,
                    streak: true,
                    drag: 0.0,
                },
                Mesh3d(self.cube.clone()),
                MeshMaterial3d(mat),
                Transform::from_translation(at + toward * 0.05).with_scale(Vec3::splat(size)),
                NotShadowCaster,
            ));
        }
    }

    /// Лёгкие частицы (опилки, пыль, листья, травинки): вылетают из точки удара веером вдоль
    /// нормали `out`, быстро тормозят о воздух и медленно опускаются, покачиваясь.
    #[allow(clippy::too_many_arguments)]
    pub fn flakes(
        &mut self,
        commands: &mut Commands,
        mats: &mut Assets<StandardMaterial>,
        rng: &mut Rng,
        at: Vec3,
        out: Vec3,
        colors: &[[f32; 3]],
        count: usize,
        size: (f32, f32),
    ) {
        if colors.is_empty() {
            return;
        }
        for _ in 0..count {
            let c = colors[(rng.next() * colors.len() as f32) as usize % colors.len()];
            let s = rng.range(size.0, size.1);
            let dir = (out + Vec3::new(rng.sym(), rng.range(0.2, 1.0), rng.sym()) * 0.9).normalize_or(Vec3::Y);
            commands.spawn((
                Debris {
                    vel: dir * rng.range(1.6, 3.4),
                    spin: Vec3::new(rng.sym(), rng.sym(), rng.sym()) * 10.0,
                    age: 0.0,
                    life: rng.range(0.7, 1.3),
                    size: s,
                    rest: 0.0,
                    streak: false,
                    drag: rng.range(3.0, 5.0),
                },
                Mesh3d(self.cube.clone()),
                MeshMaterial3d(self.material(mats, c)),
                Transform::from_translation(at + out * 0.04)
                    .with_rotation(Quat::from_euler(EulerRot::XYZ, rng.sym() * 3.0, rng.sym() * 3.0, rng.sym() * 3.0))
                    .with_scale(Vec3::new(s, s * 0.45, s)),
                NotShadowCaster,
            ));
        }
    }

    pub fn burst(
        &mut self,
        commands: &mut Commands,
        mats: &mut Assets<StandardMaterial>,
        rng: &mut Rng,
        b: Burst,
    ) {
        for _ in 0..b.count {
            let c = b.colors[(rng.next() * b.colors.len() as f32) as usize % b.colors.len()];
            let size = rng.range(b.size.0, b.size.1);
            let off = Vec3::new(rng.sym(), rng.sym(), rng.sym()) * b.spread;
            let out = Vec3::new(rng.sym(), 0.0, rng.sym()).normalize_or(Vec3::X);
            let vel = out * b.speed * rng.range(0.4, 1.0)
                + Vec3::Y * b.up * rng.range(0.5, 1.2)
                + b.push * rng.range(0.5, 1.0);
            commands.spawn((
                Debris {
                    vel,
                    spin: Vec3::new(rng.sym(), rng.sym(), rng.sym()) * 8.0,
                    age: 0.0,
                    life: b.life * rng.range(0.8, 1.2),
                    size,
                    rest: 0.0,
                    streak: false,
                    drag: 0.0,
                },
                Mesh3d(self.cube.clone()),
                MeshMaterial3d(self.material(mats, c)),
                Transform::from_translation(b.at + off)
                    .with_rotation(Quat::from_euler(
                        EulerRot::XYZ,
                        rng.sym() * 3.0,
                        rng.sym() * 3.0,
                        rng.sym() * 3.0,
                    ))
                    .with_scale(Vec3::splat(size)),
                NotShadowCaster,
            ));
        }
    }
}

pub fn update(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(Entity, &mut Debris, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.05);
    for (e, mut d, mut tf) in &mut q {
        d.age += dt;
        let wet = tf.translation.y < WATER_Y;
        if wet {
            // В воде: тонет медленно, вязко, кружится слабее.
            d.vel.y -= 2.5 * dt;
            let drag = (-3.0 * dt).exp();
            d.vel *= drag;
            d.spin *= drag;
        } else if d.drag > 0.0 {
            // Лёгкое: тормозит о воздух, падает не быстрее ~1 м/с и покачивается.
            let k = (-d.drag * dt).exp();
            d.vel *= k;
            d.vel.y = (d.vel.y - 6.0 * dt).max(-1.0);
            let sway = (d.age * 7.0 + d.size * 900.0).sin() * 0.6;
            d.vel.x += sway * dt;
        } else {
            d.vel.y -= 20.0 * dt;
        }
        tf.translation += d.vel * dt;
        let ground = crate::camp::mine::ground(tf.translation) + d.size * 0.5;
        if tf.translation.y < ground {
            tf.translation.y = ground;
            if d.vel.y < -1.5 && !wet {
                d.vel.y = -d.vel.y * 0.3;
            } else {
                d.vel.y = 0.0;
            }
            d.vel.x *= 0.55;
            d.vel.z *= 0.55;
            d.spin *= 0.5;
            d.rest += dt;
        }
        let spin = d.spin * dt;
        tf.rotate(Quat::from_euler(EulerRot::XYZ, spin.x, spin.y, spin.z));
        // Под водой, коснувшись дна, тает почти сразу.
        if wet && d.rest > 0.0 && d.rest <= dt {
            d.life = d.life.min(d.age + 0.9);
        }
        if d.streak {
            // Черта вдоль скорости: длина по скорости, к концу жизни тоньше.
            let k = (1.0 - d.age / d.life).clamp(0.0, 1.0);
            let speed = d.vel.length();
            if speed > 0.01 {
                let dir = d.vel / speed;
                let up = if dir.y.abs() > 0.95 { Vec3::X } else { Vec3::Y };
                tf.rotation = Transform::IDENTITY.looking_to(dir, up).rotation;
            }
            let w = d.size * (0.4 + 0.6 * k);
            tf.scale = Vec3::new(w, w, (speed * 0.025).clamp(d.size, 0.12));
        } else {
            let fade = ((d.life - d.age) / 0.5).clamp(0.0, 1.0);
            let flat = if d.drag > 0.0 { 0.45 } else { 1.0 };
            tf.scale = Vec3::new(d.size, d.size * flat, d.size) * fade;
        }
        if d.age >= d.life {
            commands.entity(e).despawn();
        }
    }
}
