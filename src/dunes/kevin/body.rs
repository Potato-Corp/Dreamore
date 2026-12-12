//! Тело Кевина: путь головы (кольцевой буфер) и сегменты «след в след».
//!
//! Каждый кадр голова кладёт точку в `PathBuf` (не чаще `PATH_STEP` м). Сегмент i ставится на
//! этом пути на расстоянии `i * SEG_SPACING` за головой и смотрит вдоль касательной, поэтому тело
//! проходит ровно там, где прошла голова. Поверх — живые мелочи: перистальтика (радиус ±6 %,
//! волна к хвосту), лёгкое скручивание, затухающий хлыст вбок после резких поворотов, «дыхание»
//! закрытых лепестков. Целиком под песком тело скрыто и не пересчитывается.

use super::model::{self, KevinMat};
use super::tuning as k;
use super::Kevin;
use crate::pixel::PixelSettings;
use crate::pixel_material::PixelMaterials;
use bevy::prelude::*;
use std::f32::consts::TAU;

/// Сколько точек нужно на путь: сегменты через полшага (для касательных).
pub const SAMPLES: usize = k::SEGMENTS * 2 + 1;

/// Путь головы: кольцевой буфер фиксированного размера, без выделений памяти в кадре.
#[derive(Clone, Debug)]
pub struct PathBuf {
    pts: Vec<Vec3>,
    start: usize,
    len: usize,
}

impl Default for PathBuf {
    fn default() -> Self {
        Self { pts: vec![Vec3::ZERO; k::PATH_POINTS], start: 0, len: 0 }
    }
}

impl PathBuf {
    /// Начать заново: тело прямой линией позади головы (`back` — от головы к хвосту).
    pub fn reset(&mut self, head: Vec3, back: Vec3) {
        self.start = 0;
        self.len = 0;
        let back = back.normalize_or(Vec3::Z);
        let n = ((k::SEGMENTS as f32 * k::SEG_SPACING + 10.0) / k::PATH_STEP) as usize;
        for i in (0..n.min(k::PATH_POINTS)).rev() {
            self.put(head + back * (i as f32 * k::PATH_STEP));
        }
    }

    fn put(&mut self, p: Vec3) {
        let cap = self.pts.len();
        if self.len < cap {
            self.pts[(self.start + self.len) % cap] = p;
            self.len += 1;
        } else {
            self.pts[self.start] = p;
            self.start = (self.start + 1) % cap;
        }
    }

    pub fn newest(&self) -> Option<Vec3> {
        (self.len > 0).then(|| self.pts[(self.start + self.len - 1) % self.pts.len()])
    }

    /// Положить точку головы (если она отошла от последней хотя бы на `PATH_STEP`).
    pub fn push(&mut self, p: Vec3) {
        if self.newest().is_some_and(|n| n.distance_squared(p) < k::PATH_STEP * k::PATH_STEP) {
            return;
        }
        self.put(p);
    }

    /// Точки от новых к старым.
    pub fn iter_back(&self) -> impl Iterator<Item = Vec3> + '_ {
        let cap = self.pts.len();
        (0..self.len).rev().map(move |i| self.pts[(self.start + i) % cap])
    }

    /// Точки на пути через каждые `SEG_SPACING / 2` м от головы (`out[0]` — сама голова).
    pub fn place(&self, head: Vec3, out: &mut [Vec3; SAMPLES]) {
        let step = k::SEG_SPACING * 0.5;
        out[0] = head;
        let mut j = 1;
        let mut prev = head;
        let mut acc = 0.0;
        let mut dir = Vec3::Z;
        for p in self.iter_back() {
            let l = prev.distance(p);
            if l < 1e-5 {
                continue;
            }
            dir = (p - prev) / l;
            while j < SAMPLES && acc + l >= j as f32 * step {
                out[j] = prev + dir * (j as f32 * step - acc);
                j += 1;
            }
            if j >= SAMPLES {
                return;
            }
            acc += l;
            prev = p;
        }
        // Путь короче тела — хвост продолжает последнее направление.
        while j < SAMPLES {
            out[j] = prev + dir * (j as f32 * step - acc);
            j += 1;
        }
    }
}

/// Поза сегмента: где, куда смотрит (к голове), где у него спина.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SegPose {
    pub pos: Vec3,
    pub fwd: Vec3,
    pub up: Vec3,
}

/// Позы всех сегментов по точкам пути: касательная — через соседей, спина переносится от головы
/// параллельно (не крутится рывком, даже если тело встаёт вертикально).
pub fn poses(q: &[Vec3; SAMPLES], head_fwd: Vec3, out: &mut [SegPose; k::SEGMENTS]) {
    let mut up = if head_fwd.y.abs() < 0.98 { Vec3::Y } else { Vec3::Z };
    for (i, o) in out.iter_mut().enumerate() {
        let c = 2 * i;
        let fwd = if i == 0 { head_fwd } else { (q[c - 1] - q[c + 1]).normalize_or(head_fwd) };
        up = (up - fwd * up.dot(fwd)).normalize_or(fwd.any_orthonormal_vector());
        *o = SegPose { pos: q[c], fwd, up };
    }
}

/// Живое движение поверх позы: перистальтика (масштаб радиуса), скручивание, хлыст вбок.
pub fn living(i: usize, t: f32, whip: f32, p: SegPose) -> Transform {
    let n = k::SEGMENTS as f32;
    let fi = i as f32;
    let peri = 1.0 + k::PERI_AMP * (fi * k::PERI_WAVE - t * TAU * k::PERI_HZ).sin();
    let twist = k::TWIST * (fi * 0.21 + t * 0.6).sin();
    let side = p.fwd.cross(p.up).normalize_or_zero();
    let lag = (fi / n).powf(1.2);
    let whip_off = side * whip * lag * (fi * 0.32 - t * 5.5).sin();
    let rot = Transform::from_translation(Vec3::ZERO).looking_to(p.fwd, p.up).rotation * Quat::from_rotation_z(twist);
    Transform { translation: p.pos + whip_off, rotation: rot, scale: Vec3::new(peri, peri, 1.0) }
}

#[derive(Component)]
pub struct KevinRoot;

#[derive(Component)]
pub struct Seg(pub usize);

#[derive(Component)]
pub struct Petal(pub usize);

/// Тело создано.
#[derive(Resource)]
pub struct BodySpawned;

fn spawn(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<KevinMat>>,
    mut pm: ResMut<PixelMaterials>,
    settings: Res<PixelSettings>,
) {
    let (body, throat) = model::materials(&mut pm, &settings, &mut mats);
    let root = commands.spawn((KevinRoot, Name::new("Kevin"), Transform::default(), Visibility::Hidden)).id();
    for i in 0..k::SEGMENTS {
        let seg = commands
            .spawn((Seg(i), Mesh3d(meshes.add(model::segment(i))), MeshMaterial3d(body.clone()), Transform::default(), Visibility::Inherited, ChildOf(root)))
            .id();
        if i == 0 {
            commands.spawn((Mesh3d(meshes.add(model::throat())), MeshMaterial3d(throat.clone()), Transform::default(), ChildOf(seg)));
            for n in 0..4 {
                commands.spawn((
                    Petal(n),
                    Mesh3d(meshes.add(model::petal(n))),
                    MeshMaterial3d(body.clone()),
                    Transform::from_translation(model::petal_hinge(n)),
                    ChildOf(seg),
                ));
            }
        }
    }
    commands.insert_resource(BodySpawned);
}

/// Рабочие массивы позы (точки пути и позы сегментов).
type Scratch = ([Vec3; SAMPLES], [SegPose; k::SEGMENTS]);

/// Поставить тело по пути (только когда Кевин виден).
fn pose(
    kevin: Res<Kevin>,
    mut root: Query<&mut Visibility, With<KevinRoot>>,
    mut segs: Query<(&Seg, &mut Transform), Without<Petal>>,
    mut petals: Query<(&Petal, &mut Transform), Without<Seg>>,
    mut q: Local<Option<Box<Scratch>>>,
) {
    let show = kevin.visible();
    if let Ok(mut v) = root.single_mut() {
        v.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
    }
    if !show {
        return;
    }
    let buf = q.get_or_insert_with(|| Box::new(([Vec3::ZERO; SAMPLES], [SegPose { pos: Vec3::ZERO, fwd: Vec3::Z, up: Vec3::Y }; k::SEGMENTS])));
    let (pts, ps) = &mut **buf;
    kevin.path.place(kevin.head.pos, pts);
    poses(pts, kevin.head.dir(), ps);
    for (s, mut tf) in &mut segs {
        *tf = living(s.0, kevin.t, kevin.whip, ps[s.0]);
    }
    let breath = (0.5 + 0.5 * (kevin.t * TAU * k::PETAL_BREATH_HZ).sin()) * k::PETAL_BREATH_DEG;
    // Лепестки никогда не сходятся в гладкий конус: всегда разведены на PETAL_REST_DEG.
    let rest = k::PETAL_REST_DEG + breath;
    let open = rest + kevin.mouth * (k::PETAL_OPEN_DEG - rest);
    for (p, mut tf) in &mut petals {
        // Лепестки чуть вразнобой.
        let a = (open + (p.0 as f32 * 1.7 + kevin.t * 2.0).sin() * 0.6).to_radians();
        tf.rotation = Quat::from_axis_angle(model::petal_axis(p.0), -a);
    }
}

pub fn plugin(app: &mut App) {
    app.add_plugins(MaterialPlugin::<KevinMat>::default())
        .add_systems(Update, spawn.run_if(not(resource_exists::<BodySpawned>)).run_if(crate::menu::in_world))
        .add_systems(Update, pose.run_if(resource_exists::<BodySpawned>).after(super::KevinSystems));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_keep_spacing_along_the_path() {
        let mut path = PathBuf::default();
        path.reset(Vec3::ZERO, Vec3::Z);
        // Голова идёт по извилистой линии 200 м.
        let mut head = Vec3::ZERO;
        let mut yaw: f32 = 0.0;
        for i in 0..2000 {
            yaw += (i as f32 * 0.01).sin() * 0.02;
            head += Vec3::new(yaw.sin(), (i as f32 * 0.02).sin() * 0.05, -yaw.cos()) * 0.1;
            path.push(head);
        }
        let mut q = [Vec3::ZERO; SAMPLES];
        path.place(head, &mut q);
        for i in 0..SAMPLES - 1 {
            let d = q[i].distance(q[i + 1]);
            // Хорда не длиннее дуги и почти равна ей (путь плавный).
            assert!(d <= k::SEG_SPACING * 0.5 + 1e-3 && d > k::SEG_SPACING * 0.5 * 0.97, "{i}: {d}");
        }
    }

    #[test]
    fn body_follows_where_the_head_went() {
        // Голова повернула на 90°: хвост ещё на старой прямой, середина — на дуге.
        let mut path = PathBuf::default();
        path.reset(Vec3::ZERO, Vec3::Z);
        let mut head = Vec3::ZERO;
        for _ in 0..300 {
            head += Vec3::new(0.0, 0.0, -0.1);
            path.push(head);
        }
        for _ in 0..300 {
            head += Vec3::new(0.1, 0.0, 0.0);
            path.push(head);
        }
        let mut q = [Vec3::ZERO; SAMPLES];
        path.place(head, &mut q);
        // Сегмент 10 (15 м за головой) — ещё на новом отрезке (z = -30), хвост — на старом (x = 0).
        assert!((q[20].z + 30.0).abs() < 0.01);
        assert!(q[SAMPLES - 1].x.abs() < 0.01);
    }

    #[test]
    fn ring_buffer_is_fixed_size() {
        let mut path = PathBuf::default();
        for i in 0..10_000 {
            path.push(Vec3::new(i as f32 * 0.3, 0.0, 0.0));
        }
        assert_eq!(path.iter_back().count(), k::PATH_POINTS);
        assert_eq!(path.newest(), Some(Vec3::new(9999.0 * 0.3, 0.0, 0.0)));
    }

    #[test]
    fn frames_stay_orthonormal_even_vertical() {
        let mut q = [Vec3::ZERO; SAMPLES];
        for (i, p) in q.iter_mut().enumerate() {
            // Дуга из горизонтали в вертикаль.
            let a = i as f32 / SAMPLES as f32 * 1.6;
            *p = Vec3::new(0.0, -a.sin() * 40.0, a.cos() * 40.0);
        }
        let mut ps = [SegPose { pos: Vec3::ZERO, fwd: Vec3::Z, up: Vec3::Y }; k::SEGMENTS];
        poses(&q, (q[0] - q[1]).normalize(), &mut ps);
        for p in ps {
            assert!((p.up.length() - 1.0).abs() < 1e-3 && p.up.dot(p.fwd).abs() < 1e-3);
        }
    }
}
