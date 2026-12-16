//! Удаление мира (правка 2026-12-16): строка рассыпается на пиксели слева направо, потом её место
//! плавно схлопывается и окно становится ниже. Сам мир удалён сразу, анимация — только картинка:
//! `menu::rebuild` ждёт, пока она кончится. Без «Живого интерфейса» строка просто исчезает.

use super::*;

/// Строка мира в списке.
#[derive(Component)]
pub(super) struct WorldRow(pub String);

/// Удалённый мир, чья строка ещё рассыпается.
pub(super) struct Gone {
    id: String,
    t: f32,
    /// Высота строки, точек интерфейса; 0 — ещё не началось.
    height: f32,
    last: bool,
    size: UVec2,
    image: Handle<Image>,
    bits: Vec<Bit>,
    /// Сколько ждём снимок окна; 0 — ещё не просили.
    wait: f32,
}

/// Снимок окна в миг удаления: пиксели строки берут с него настоящие цвета.
#[derive(Resource, Default)]
pub(super) struct RowShot(Option<Image>);

/// Дольше этого снимок не ждём, с: рассыплется условными цветами.
const SHOT_WAIT: f32 = 0.3;

/// Средний цвет снимка (sRGB) в прямоугольнике точек экрана.
fn average(img: &bevy::image::Image, from: Vec2, size: f32) -> Option<[u8; 4]> {
    let (w, h) = (img.width(), img.height());
    let mut sum = Vec3::ZERO;
    const N: usize = 3;
    for i in 0..N * N {
        let p = from + (Vec2::new((i % N) as f32, (i / N) as f32) + 0.5) / N as f32 * size;
        if p.x < 0.0 || p.y < 0.0 || p.x >= w as f32 || p.y >= h as f32 {
            return None;
        }
        // Окно без пометки sRGB отдаёт те же экранные числа, но под видом линейных: берём как есть.
        sum += match img.get_color_at(p.x as u32, p.y as u32).ok()? {
            Color::LinearRgba(c) => Vec3::new(c.red, c.green, c.blue),
            c => {
                let c = c.to_srgba();
                Vec3::new(c.red, c.green, c.blue)
            }
        };
    }
    let c = (sum / (N * N) as f32 * 255.0).round();
    Some([c.x as u8, c.y as u8, c.z as u8, 255])
}

impl Gone {
    pub fn new(id: String) -> Self {
        Self { id, t: 0.0, height: 0.0, last: false, size: UVec2::ZERO, image: default(), bits: Vec::new(), wait: 0.0 }
    }
}

/// Один пиксель строки: место, скорость, когда оторвётся и сколько живёт.
struct Bit {
    at: Vec2,
    speed: Vec2,
    start: f32,
    life: f32,
    color: [u8; 4],
}

/// Сторона пикселя, точек интерфейса, и поле вокруг строки, куда пиксели разлетаются (в пикселях).
const CELL: f32 = 3.0;
const PAD: UVec2 = UVec2::new(34, 24);
/// Когда начинает схлопываться место, за сколько, и когда всё кончилось, с.
const FOLD_AT: f32 = 0.62;
const FOLD_SECS: f32 = 0.42;
const DONE: f32 = 1.15;
/// Промежуток между строками списка и высота надписи «Пока ни одного мира» с промежутком окна.
const GAP: f32 = 12.0;
const EMPTY: f32 = 34.0;

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn noise(i: u32, k: u32) -> f32 {
    let mut h = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85eb_ca6b) ^ 0x5bd1_e995;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^= h >> 15;
    (h & 0xff_ffff) as f32 / 16_777_215.0
}

/// Нарисовать разлёт в момент `t`.
fn paint(data: &mut [u8], size: UVec2, bits: &[Bit], t: f32) {
    data.fill(0);
    for b in bits {
        let s = (t - b.start).max(0.0);
        let k = s / b.life;
        if k >= 1.0 {
            continue;
        }
        let p = b.at + b.speed * s + Vec2::new(0.0, -14.0) * s * s;
        if p.x < 0.0 || p.y < 0.0 || p.x >= size.x as f32 || p.y >= size.y as f32 {
            continue;
        }
        let i = ((p.y as u32 * size.x + p.x as u32) * 4) as usize;
        data[i..i + 3].copy_from_slice(&b.color[..3]);
        // Гаснет ступенями, как экран при появлении.
        data[i + 3] = (f32::from(b.color[3]) * ((1.0 - k) * 4.0).ceil() / 4.0) as u8;
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn vanish(
    mut commands: Commands,
    time: Res<Time<Real>>,
    screen: Res<Screen>,
    mut confirm: ResMut<Confirm>,
    mut dirty: ResMut<MenuDirty>,
    (mut images, mut shot): (ResMut<Assets<Image>>, ResMut<RowShot>),
    mut rows: Query<(Entity, &WorldRow, &mut Node, &ComputedNode, &UiGlobalTransform)>,
    kids: Query<&Children>,
    looks: Query<(&ComputedNode, &UiGlobalTransform, Option<&TextColor>, Option<&FxButton>), Without<WorldRow>>,
) {
    if confirm.1.is_none() {
        return;
    }
    let count = rows.iter().count();
    let here = *screen == Screen::Worlds;
    let Some(gone) = confirm.1.as_mut() else {
        return;
    };
    let row = rows.iter_mut().find(|r| r.1.0 == gone.id).filter(|_| here && gone.t < DONE);
    let Some((e, _, mut node, computed, tf)) = row else {
        confirm.1 = None;
        dirty.0 = true;
        return;
    };
    if gone.height <= 0.0 {
        // Сначала снимок окна (строка пока стоит целая), потом разлёт: так буквы, кнопки и фон
        // рассыпаются своими цветами, а не условными.
        if gone.wait == 0.0 {
            shot.0 = None;
            commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(
                |done: On<bevy::render::view::screenshot::ScreenshotCaptured>, mut shot: ResMut<RowShot>| shot.0 = Some(done.image.clone()),
            );
        }
        gone.wait += time.delta_secs().clamp(1e-3, 0.05);
        if shot.0.is_none() && gone.wait < SHOT_WAIT {
            return;
        }
        let photo = shot.0.take();
        let px = computed.inverse_scale_factor();
        let whole = computed.size() * px;
        let min = (tf.translation - computed.size() * 0.5) * px;
        gone.height = whole.y.max(1.0);
        gone.last = count == 1;
        let inner = (whole / CELL).ceil().as_uvec2().max(UVec2::ONE);
        gone.size = inner + PAD * 2;
        // Цвета: фон строки, поверх кнопки, поверх — буквы (половина пикселей, чтобы читалось как текст).
        let mut inside: Vec<(Rect, [u8; 4], bool)> = kids
            .iter_descendants(e)
            .filter_map(|k| looks.get(k).ok())
            .filter_map(|(n, tf, ink, button)| {
                let r = Rect::from_center_size(tf.translation * px - min, n.size() * px);
                match (ink, button) {
                    (_, Some(b)) => Some((r, if matches!(b.look, Look::Chosen(_)) { [214, 52, 52, 240] } else { [66, 78, 186, 240] }, false)),
                    (Some(c), _) => Some((r, c.0.to_srgba().to_u8_array(), true)),
                    _ => None,
                }
            })
            .collect();
        inside.sort_by_key(|i| i.2);
        gone.bits = (0..inner.x * inner.y)
            .map(|i| {
                let at = UVec2::new(i % inner.x, i / inner.x);
                let p = (at.as_vec2() + 0.5) * CELL;
                let seen = photo.as_ref().and_then(|img| average(img, (min + at.as_vec2() * CELL) / px, CELL / px));
                let color = seen.unwrap_or_else(|| inside.iter().rev().find(|(r, _, letters)| r.contains(p) && (!letters || noise(i, 9) < 0.5)).map_or([10, 14, 52, 150], |c| c.1));
                Bit {
                    at: (at + PAD).as_vec2() + 0.5,
                    speed: Vec2::new(8.0 + 36.0 * noise(i, 1), -16.0 + 26.0 * noise(i, 2)),
                    start: 0.06 + 0.34 * at.x as f32 / inner.x as f32 + 0.16 * noise(i, 3),
                    life: 0.28 + 0.30 * noise(i, 4),
                    color,
                }
            })
            .collect();
        let mut data = vec![0; (gone.size.x * gone.size.y * 4) as usize];
        paint(&mut data, gone.size, &gone.bits, 0.0);
        gone.image = images.add(crate::death_system::pixel_image(gone.size.x, gone.size.y, data));
        let at = min - PAD.as_vec2() * CELL;
        let size = gone.size.as_vec2() * CELL;
        // Поверх окна и не внутри списка: там пиксели обрезались бы его краем.
        commands.spawn((
            MenuRoot,
            Node { position_type: PositionType::Absolute, left: Val::Px(at.x), top: Val::Px(at.y), width: Val::Px(size.x), height: Val::Px(size.y), ..default() },
            ImageNode { image: gone.image.clone(), image_mode: NodeImageMode::Stretch, ..default() },
            GlobalZIndex(32),
            Pickable::IGNORE,
        ));
        // Сама строка: содержимое сразу сменяется пикселями, место остаётся.
        node.height = Val::Px(whole.y);
        node.min_height = Val::Px(0.0);
        node.overflow = Overflow::clip();
        commands.entity(e).remove::<BackgroundGradient>().despawn_children();
        return;
    }
    gone.t += time.delta_secs().min(1.0 / 30.0);
    if let Some(mut img) = images.get_mut(&gone.image)
        && let Some(data) = img.data.as_mut()
    {
        paint(data, gone.size, &gone.bits, gone.t);
    }
    let k = smooth((gone.t - FOLD_AT) / FOLD_SECS);
    let to = if gone.last { EMPTY } else { 0.0 };
    node.height = Val::Px(gone.height + (to - gone.height) * k);
    node.padding = UiRect::axes(Val::Px(16.0), Val::Px(10.0 * (1.0 - k)));
    // У последней строки соседей нет — и промежутка под ней тоже.
    node.margin = UiRect::bottom(Val::Px(if gone.last { 0.0 } else { -GAP * k }));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Цвета берутся со снимка окна как есть, в любом из его форматов.
    #[test]
    fn pixels_keep_the_real_colors() {
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat as F};
        for (f, px) in [(F::Rgba8UnormSrgb, [200u8, 90, 30, 255]), (F::Bgra8UnormSrgb, [30, 90, 200, 255]), (F::Bgra8Unorm, [30, 90, 200, 255])] {
            let img = Image::new_fill(Extent3d { width: 8, height: 8, depth_or_array_layers: 1 }, TextureDimension::D2, &px, f, default());
            assert_eq!(average(&img, Vec2::splat(2.0), 3.0), Some([200, 90, 30, 255]), "{f:?}");
            assert_eq!(average(&img, Vec2::splat(7.0), 3.0), None, "за краем снимка цвета нет");
        }
    }

    #[test]
    fn world_row_scatters_completely() {
        let size = UVec2::new(40, 30);
        let bits: Vec<Bit> = (0..60)
            .map(|i| Bit { at: Vec2::new(5.0 + (i % 20) as f32, 10.0 + (i / 20) as f32), speed: Vec2::new(10.0, -5.0), start: 0.5 * noise(i, 3), life: 0.5, color: [255, 0, 0, 255] })
            .collect();
        let mut data = vec![0u8; (size.x * size.y * 4) as usize];
        let lit = |d: &[u8]| d.chunks(4).filter(|c| c[3] > 0).count();
        paint(&mut data, size, &bits, 0.0);
        assert_eq!(lit(&data), 60, "в начале строка целая");
        paint(&mut data, size, &bits, 0.5);
        assert!((1..60).contains(&lit(&data)));
        paint(&mut data, size, &bits, DONE);
        assert_eq!(lit(&data), 0, "к концу ничего не осталось");
    }
}
