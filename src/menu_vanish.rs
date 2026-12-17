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
}

/// Буквы строки: атлас шрифта, место буквы на экране (физические пиксели), её кусок атласа и цвет.
struct Letter {
    atlas: AssetId<Image>,
    at: Rect,
    from: Rect,
    ink: [f32; 3],
}

/// Насколько клетка `from..from + size` закрашена буквами и каким цветом. Раньше цвета брались со снимка
/// всего окна, но кадр со снимком мигал пустым экраном (правка 2026-12-17).
fn ink(letters: &[Letter], images: &Assets<Image>, from: Vec2, size: f32) -> Option<([f32; 3], f32)> {
    let cell = Rect::from_corners(from, from + size);
    let mut best: Option<([f32; 3], f32)> = None;
    for l in letters.iter().filter(|l| !l.at.intersect(cell).is_empty()) {
        let Some(img) = images.get(l.atlas) else { continue };
        let mut sum = 0.0;
        const N: usize = 3;
        for i in 0..N * N {
            let p = from + (Vec2::new((i % N) as f32, (i / N) as f32) + 0.5) / N as f32 * size;
            if l.at.contains(p) {
                let q = l.from.min + (p - l.at.min);
                sum += img.get_color_at(q.x as u32, q.y as u32).map_or(0.0, |c| c.alpha());
            }
        }
        let k = sum / (N * N) as f32;
        if best.is_none_or(|b| k > b.1) {
            best = Some((l.ink, k));
        }
    }
    best
}

impl Gone {
    pub fn new(id: String) -> Self {
        Self { id, t: 0.0, height: 0.0, last: false, size: UVec2::ZERO, image: default(), bits: Vec::new() }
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
    mut images: ResMut<Assets<Image>>,
    mut rows: Query<(Entity, &WorldRow, &mut Node, &ComputedNode, &UiGlobalTransform)>,
    kids: Query<&Children>,
    looks: Query<(&ComputedNode, &UiGlobalTransform, Option<&FxButton>), Without<WorldRow>>,
    texts: Query<(&ComputedNode, &UiGlobalTransform, &TextColor, &bevy::text::TextLayoutInfo)>,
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
        let px = computed.inverse_scale_factor();
        let whole = computed.size() * px;
        let min = (tf.translation - computed.size() * 0.5) * px;
        gone.height = whole.y.max(1.0);
        gone.last = count == 1;
        let inner = (whole / CELL).ceil().as_uvec2().max(UVec2::ONE);
        gone.size = inner + PAD * 2;
        // Цвета: фон строки, поверх скруглённые кнопки, поверх — настоящие буквы из атласа шрифта.
        let buttons: Vec<(Rect, [f32; 3])> = kids
            .iter_descendants(e)
            .filter_map(|k| looks.get(k).ok())
            .filter_map(|(n, tf, b)| Some((Rect::from_center_size(tf.translation * px - min, n.size() * px), if matches!(b?.look, Look::Chosen(_)) { [0.84, 0.20, 0.20] } else { [0.26, 0.31, 0.73] })))
            .collect();
        let letters: Vec<Letter> = kids
            .iter_descendants(e)
            .filter_map(|k| texts.get(k).ok())
            .flat_map(|(n, tf, c, info)| {
                let (corner, c) = (tf.translation - n.size() * 0.5, c.0.to_srgba());
                info.glyphs.iter().map(move |g| Letter {
                    atlas: g.atlas_info.texture,
                    at: Rect::from_center_size(corner + g.position, g.atlas_info.rect.size()),
                    from: g.atlas_info.rect,
                    ink: [c.red, c.green, c.blue],
                })
            })
            .collect();
        gone.bits = (0..inner.x * inner.y)
            .map(|i| {
                let at = UVec2::new(i % inner.x, i / inner.x);
                let p = (at.as_vec2() + 0.5) * CELL;
                let on = buttons.iter().find(|(r, _)| {
                    // Кнопки — капсулы: углы за скруглением остаются фоном.
                    let half = r.half_size();
                    let round = half.min_element();
                    ((p - r.center()).abs() - (half - round)).max(Vec2::ZERO).length() <= round
                });
                let (mut c, mut a) = on.map_or(([0.06, 0.07, 0.22], 0.62), |b| (b.1, 0.94));
                if let Some((l, k)) = ink(&letters, &images, (min + at.as_vec2() * CELL) / px, CELL / px) {
                    c = [0, 1, 2].map(|i| c[i] + (l[i] - c[i]) * k);
                    a += (1.0 - a) * k;
                }
                let color = [c[0], c[1], c[2], a].map(|v| (v * 255.0).round() as u8);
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
