//! Удаление мира (правка 2026-12-16): строка рассыпается на пиксели слева направо, потом её место
//! плавно схлопывается и окно становится ниже. Правка 2026-12-18: сначала строка постепенно крупнеет
//! пикселями (`STEPS`), а не сразу; кнопка держит свои тёплые цвета (`button_ink`), а не чистый красный. Сам мир удалён сразу, анимация — только картинка:
//! `menu::rebuild` ждёт, пока она кончится. Без «Живого интерфейса» строка просто исчезает.

use super::*;

/// Строка мира в списке.
#[derive(Component)]
pub(super) struct WorldRow(pub String);

/// Удалённый мир, чья строка ещё рассыпается. Их может быть несколько: второй мир удаляют, пока
/// рассыпается первый (баг 2026-12-19 — первая строка застывала).
pub(super) struct Gone {
    id: String,
    t: f32,
    /// Высота строки, точек интерфейса; 0 — ещё не началось.
    height: f32,
    last: bool,
    size: UVec2,
    image: Handle<Image>,
    /// Картинка поверх окна: едет за строкой, пока выше схлопываются другие.
    over: Option<Entity>,
    bits: Vec<Bit>,
    /// Строка точка в точку (`inner` клеток по `CELL`) — с неё начинается укрупнение.
    fine: Vec<[u8; 4]>,
    inner: UVec2,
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
        Self { id, t: 0.0, height: 0.0, last: false, size: UVec2::ZERO, image: default(), over: None, bits: Vec::new(), fine: Vec::new(), inner: UVec2::ZERO }
    }
}

/// Один пиксель строки (квадрат `BLOCK` клеток): место, скорость, когда оторвётся и сколько живёт.
struct Bit {
    at: Vec2,
    speed: Vec2,
    start: f32,
    life: f32,
    color: [u8; 4],
}

/// Сторона клетки картинки, точек интерфейса, и поле вокруг строки, куда пиксели разлетаются (в клетках).
const CELL: f32 = 1.0;
const PAD: UVec2 = UVec2::new(102, 72);
/// Укрупнение: с какого времени (с) пиксель какой стороны (клеток). Последний — размер разлетающихся кусочков.
const STEPS: [(f32, u32); 4] = [(0.0, 1), (0.16, 2), (0.32, 3), (0.48, 4)];
const BLOCK: u32 = 4;
/// Разлёт начинается после укрупнения.
const SCATTER: f32 = 0.62;
/// Когда начинает схлопываться место, за сколько, и когда всё кончилось, с.
const FOLD_AT: f32 = SCATTER + 0.62;
const FOLD_SECS: f32 = 0.42;
const DONE: f32 = SCATTER + 1.15;

/// Цвет кнопки в точке: живой градиент тона слева направо, чуть подсвеченный тёплым, как под мышкой.
fn button_ink(look: Option<Look>, x: f32) -> [f32; 3] {
    match look {
        Some(Look::Chosen(tone) | Look::Warm(tone)) => {
            let [a, b, c] = crate::ui_fx::tone_edge(tone);
            let (from, to, k) = if x < 0.5 { (a, b, x * 2.0) } else { (b, c, x * 2.0 - 1.0) };
            let glow = [1.0, 0.82, 0.50];
            [0, 1, 2].map(|i| {
                let v = from[i] + (to[i] - from[i]) * k;
                v + (glow[i] - v) * 0.3
            })
        }
        _ => [0.26, 0.31, 0.73],
    }
}

/// Строка пикселями стороны `step`: каждый — средний цвет своих клеток.
fn paint_coarse(data: &mut [u8], size: UVec2, fine: &[[u8; 4]], inner: UVec2, step: u32) {
    data.fill(0);
    for by in (0..inner.y).step_by(step as usize) {
        for bx in (0..inner.x).step_by(step as usize) {
            let (w, h) = (step.min(inner.x - bx), step.min(inner.y - by));
            let mut sum = [0u32; 4];
            for y in by..by + h {
                for x in bx..bx + w {
                    let c = fine[(y * inner.x + x) as usize];
                    for i in 0..4 {
                        sum[i] += u32::from(c[i]);
                    }
                }
            }
            let n = w * h;
            let c = sum.map(|v| (v / n) as u8);
            for y in by..by + h {
                let row = ((y + PAD.y) * size.x + PAD.x + bx) as usize * 4;
                for x in 0..w as usize {
                    data[row + x * 4..row + x * 4 + 4].copy_from_slice(&c);
                }
            }
        }
    }
}

/// Кадр в момент `t`: укрупнение, потом разлёт.
fn frame(data: &mut [u8], gone: &Gone, t: f32) {
    if t < SCATTER {
        let step = STEPS.iter().rev().find(|s| t >= s.0).map_or(1, |s| s.1);
        paint_coarse(data, gone.size, &gone.fine, gone.inner, step);
    } else {
        paint(data, gone.size, &gone.bits, t - SCATTER);
    }
}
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
        // Скорость и падение — в старых пикселях по 3 клетки.
        let p = b.at + (b.speed * s + Vec2::new(0.0, -14.0) * s * s) * 3.0;
        // Гаснет ступенями, как экран при появлении.
        let alpha = (f32::from(b.color[3]) * ((1.0 - k) * 4.0).ceil() / 4.0) as u8;
        for dy in 0..BLOCK {
            for dx in 0..BLOCK {
                let q = p + Vec2::new(dx as f32, dy as f32);
                if q.x < 0.0 || q.y < 0.0 || q.x >= size.x as f32 || q.y >= size.y as f32 {
                    continue;
                }
                let i = ((q.y as u32 * size.x + q.x as u32) * 4) as usize;
                data[i..i + 3].copy_from_slice(&b.color[..3]);
                data[i + 3] = alpha;
            }
        }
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
    mut overs: Query<&mut Node, Without<WorldRow>>,
    kids: Query<&Children>,
    looks: Query<(&ComputedNode, &UiGlobalTransform, Option<&FxButton>), Without<WorldRow>>,
    texts: Query<(&ComputedNode, &UiGlobalTransform, &TextColor, &bevy::text::TextLayoutInfo)>,
) {
    if confirm.1.is_empty() {
        return;
    }
    let count = rows.iter().count();
    let going = confirm.1.len();
    let mut busy = false;
    if *screen == Screen::Worlds {
        for gone in confirm.1.iter_mut().filter(|g| g.t < DONE) {
            if let Some(row) = rows.iter_mut().find(|r| r.1.0 == gone.id) {
                // Все строки уже уходят — эта последняя.
                step(&mut commands, &time, gone, row, count == going, &mut images, &mut overs, &kids, &looks, &texts);
                busy = true;
            }
        }
    }
    // Окно перестраивается, когда кончились все; до того досыпавшиеся строки стоят схлопнутыми.
    if !busy {
        confirm.1.clear();
        dirty.0 = true;
    }
}

/// Пока строки рассыпаются, окно не перестраивается — корзину в галочку и обратно меняем на месте.
pub(super) fn bins(
    mut commands: Commands,
    confirm: Res<Confirm>,
    assets: Option<Res<MenuAssets>>,
    buttons: Query<(Entity, &Act, &FxButton, &ChildOf)>,
) {
    let Some(assets) = assets.filter(|_| !confirm.1.is_empty()) else {
        return;
    };
    for (e, act, b, parent) in &buttons {
        let Act::Delete(id) = act else { continue };
        let want = confirm.0.as_ref() == Some(id);
        if want == matches!(b.look, Look::Chosen(_)) || confirm.1.iter().any(|g| g.id == *id) {
            continue;
        }
        let (icon, look) = if want { ("✔", Look::Chosen(Tone::Red)) } else { (crate::style::BIN, Look::Calm) };
        commands.entity(e).despawn();
        // Корзина в ряду последняя.
        commands.entity(parent.parent()).with_children(|p| icon_button(p, &assets.fonts, icon, act.clone(), look));
    }
}

/// Один кадр одной строки.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn step(
    commands: &mut Commands,
    time: &Time<Real>,
    gone: &mut Gone,
    (e, _, mut node, computed, tf): (Entity, &WorldRow, Mut<Node>, &ComputedNode, &UiGlobalTransform),
    last: bool,
    images: &mut Assets<Image>,
    overs: &mut Query<&mut Node, Without<WorldRow>>,
    kids: &Query<&Children>,
    looks: &Query<(&ComputedNode, &UiGlobalTransform, Option<&FxButton>), Without<WorldRow>>,
    texts: &Query<(&ComputedNode, &UiGlobalTransform, &TextColor, &bevy::text::TextLayoutInfo)>,
) {
    if gone.height <= 0.0 {
        let px = computed.inverse_scale_factor();
        let whole = computed.size() * px;
        let min = (tf.translation - computed.size() * 0.5) * px;
        gone.height = whole.y.max(1.0);
        gone.last = last;
        let inner = (whole / CELL).ceil().as_uvec2().max(UVec2::ONE);
        gone.size = inner + PAD * 2;
        // Цвета: фон строки, поверх скруглённые кнопки, поверх — настоящие буквы из атласа шрифта.
        let buttons: Vec<(Rect, Option<Look>)> = kids
            .iter_descendants(e)
            .filter_map(|k| looks.get(k).ok())
            .filter_map(|(n, tf, b)| Some((Rect::from_center_size(tf.translation * px - min, n.size() * px), Some(b?.look))))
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
        gone.inner = inner;
        gone.fine = (0..inner.x * inner.y)
            .map(|i| {
                let at = UVec2::new(i % inner.x, i / inner.x);
                let p = (at.as_vec2() + 0.5) * CELL;
                let on = buttons.iter().find(|(r, _)| {
                    // Кнопки — капсулы: углы за скруглением остаются фоном.
                    let half = r.half_size();
                    let round = half.min_element();
                    ((p - r.center()).abs() - (half - round)).max(Vec2::ZERO).length() <= round
                });
                let (mut c, mut a) = on.map_or(([0.06, 0.07, 0.22], 0.62), |(r, look)| (button_ink(*look, ((p.x - r.min.x) / r.width().max(1.0)).clamp(0.0, 1.0)), 0.94));
                if let Some((l, k)) = ink(&letters, images, (min + at.as_vec2() * CELL) / px, CELL / px) {
                    c = [0, 1, 2].map(|i| c[i] + (l[i] - c[i]) * k);
                    a += (1.0 - a) * k;
                }
                [c[0], c[1], c[2], a].map(|v| (v * 255.0).round() as u8)
            })
            .collect();
        // Разлетаются кусочки последнего шага укрупнения; скорость и задержки — как у прежних пикселей по 3 точки.
        let blocks = (inner + BLOCK - 1) / BLOCK;
        let mut coarse = vec![0; (gone.size.x * gone.size.y * 4) as usize];
        paint_coarse(&mut coarse, gone.size, &gone.fine, inner, BLOCK);
        gone.bits = (0..blocks.x * blocks.y)
            .map(|i| {
                let at = UVec2::new(i % blocks.x, i / blocks.x) * BLOCK + PAD;
                let j = ((at.y * gone.size.x + at.x) * 4) as usize;
                let x01 = (i % blocks.x) as f32 / blocks.x as f32;
                Bit {
                    at: at.as_vec2(),
                    speed: Vec2::new(8.0 + 36.0 * noise(i, 1), -16.0 + 26.0 * noise(i, 2)),
                    start: 0.06 + 0.34 * x01 + 0.16 * noise(i, 3),
                    life: 0.28 + 0.30 * noise(i, 4),
                    color: [coarse[j], coarse[j + 1], coarse[j + 2], coarse[j + 3]],
                }
            })
            .collect();
        let mut data = vec![0; (gone.size.x * gone.size.y * 4) as usize];
        frame(&mut data, gone, 0.0);
        gone.image = images.add(crate::death_system::pixel_image(gone.size.x, gone.size.y, data));
        let at = min - PAD.as_vec2() * CELL;
        let size = gone.size.as_vec2() * CELL;
        // Поверх окна и не внутри списка: там пиксели обрезались бы его краем.
        let over = commands.spawn((
            MenuRoot,
            Node { position_type: PositionType::Absolute, left: Val::Px(at.x), top: Val::Px(at.y), width: Val::Px(size.x), height: Val::Px(size.y), ..default() },
            ImageNode { image: gone.image.clone(), image_mode: NodeImageMode::Stretch, ..default() },
            GlobalZIndex(32),
            Pickable::IGNORE,
        ));
        gone.over = Some(over.id());
        // Сама строка: содержимое сразу сменяется пикселями, место остаётся.
        node.height = Val::Px(whole.y);
        node.min_height = Val::Px(0.0);
        node.overflow = Overflow::clip();
        commands.entity(e).remove::<BackgroundGradient>().despawn_children();
        return;
    }
    // Своё схлопывание сдвигает окно само, за ним картинка не едет.
    if gone.t < FOLD_AT
        && let Some(mut over) = gone.over.and_then(|o| overs.get_mut(o).ok())
    {
        let at = (tf.translation - computed.size() * 0.5) * computed.inverse_scale_factor() - PAD.as_vec2() * CELL;
        if over.left != Val::Px(at.x) || over.top != Val::Px(at.y) {
            (over.left, over.top) = (Val::Px(at.x), Val::Px(at.y));
        }
    }
    gone.t += time.delta_secs().min(1.0 / 30.0);
    if let Some(mut img) = images.get_mut(&gone.image)
        && let Some(data) = img.data.as_mut()
    {
        frame(data, gone, gone.t);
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
        assert!(lit(&data) >= 60, "в начале строка целая");
        paint(&mut data, size, &bits, 0.5);
        assert!((1..60 * 16).contains(&lit(&data)));
        paint(&mut data, size, &bits, DONE - SCATTER);
        assert_eq!(lit(&data), 0, "к концу ничего не осталось");
    }

    #[test]
    fn row_grows_coarse_step_by_step() {
        let inner = UVec2::new(8, 4);
        let size = inner + PAD * 2;
        // Шахматка из чёрного и белого: крупный пиксель — их среднее.
        let fine: Vec<[u8; 4]> = (0..32u32).map(|i| if (i % 8 + i / 8) % 2 == 0 { [0, 0, 0, 255] } else { [200, 200, 200, 255] }).collect();
        let mut data = vec![0u8; (size.x * size.y * 4) as usize];
        let at = |d: &[u8]| d[(((PAD.y) * size.x + PAD.x) * 4) as usize];
        paint_coarse(&mut data, size, &fine, inner, 1);
        assert_eq!(at(&data), 0, "сначала строка точка в точку");
        paint_coarse(&mut data, size, &fine, inner, 2);
        assert_eq!(at(&data), 100, "потом пиксели крупнее");
        assert!(STEPS.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1) && STEPS[3].0 < SCATTER, "укрупнение идёт до разлёта");
    }
}
