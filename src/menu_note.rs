//! «Игра сохранена» в Esc-меню (правка 2026-12-16): окно плавно выдвигается вниз, надпись собирается из
//! пикселей, держится, так же рассыпается, и окно возвращается.
//!
//! Настоящая надпись лежит прозрачной (`NoteText`) и даёт размер и буквы: её рисунок берётся из атласа
//! шрифта и по клеткам переносится в картинку. Состояние живёт в ресурсе: окно между этим может
//! перестроиться. Без «Живого интерфейса» надпись просто появляется и пропадает.

use super::*;
use bevy::text::TextLayoutInfo;

/// Место под надпись: последнее в окне паузы, обычно нулевой высоты.
#[derive(Component)]
pub(super) struct NoteBox;

#[derive(Component)]
pub(super) struct NoteText;

#[derive(Component)]
pub(super) struct NoteImage;

const OPEN: f32 = 0.26;
const PIXELS: f32 = 0.45;
const HOLD: f32 = 1.4;
/// Высота места и промежуток между строками окна (`panel_node`): закрытое место его съедает.
const HEIGHT: f32 = 26.0;
const GAP: f32 = 14.0;
/// Поле вокруг букв, куда разлетаются клетки, точек экрана.
const PAD: usize = 16;

/// Рисунок надписи в точках экрана.
struct Art {
    size: (usize, usize),
    /// Буквы и тень под ними, RGBA.
    data: Vec<u8>,
    cell: usize,
    image: Handle<Image>,
}

#[derive(Default)]
pub(super) struct Note {
    t: Option<f32>,
    text: String,
    art: Option<Art>,
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Насколько выдвинуто окно и насколько собрана надпись; `None` — всё кончилось.
fn phase(t: f32) -> Option<(f32, f32)> {
    let end = OPEN + PIXELS + HOLD + PIXELS + OPEN;
    (t < end).then(|| {
        let back = end - t;
        (smooth(t / OPEN).min(smooth(back / OPEN)), ((t - OPEN) / PIXELS).min((back - OPEN) / PIXELS).clamp(0.0, 1.0))
    })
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

/// Надпись, собранная на `k`: клетки слетаются на места слева направо.
fn paint(out: &mut [u8], art: &Art, k: f32) {
    out.fill(0);
    let ((w, h), c) = (art.size, art.cell);
    for by in 0..h.div_ceil(c) {
        for bx in 0..w.div_ceil(c) {
            let id = (by * 4096 + bx) as u32;
            let at = 0.45 * (bx * c) as f32 / w as f32 + 0.25 * noise(id, 1);
            let p = ((k - at) / 0.30).clamp(0.0, 1.0);
            if p <= 0.0 {
                continue;
            }
            let far = (1.0 - smooth(p)) * PAD as f32;
            let step = |v: f32| (v / c as f32).round() as i32 * c as i32;
            let (dx, dy) = (step((noise(id, 2) * 2.0 - 1.0) * far), step((noise(id, 3) * 2.0 - 1.0) * far));
            let alpha = (p * 4.0).ceil() / 4.0;
            for y in by * c..((by + 1) * c).min(h) {
                for x in bx * c..((bx + 1) * c).min(w) {
                    let from = (y * w + x) * 4;
                    let (tx, ty) = (x as i32 + dx, y as i32 + dy);
                    if art.data[from + 3] == 0 || tx < 0 || ty < 0 || tx >= w as i32 || ty >= h as i32 {
                        continue;
                    }
                    let to = (ty as usize * w + tx as usize) * 4;
                    let a = (f32::from(art.data[from + 3]) * alpha) as u8;
                    if a >= out[to + 3] {
                        out[to..to + 3].copy_from_slice(&art.data[from..from + 3]);
                        out[to + 3] = a;
                    }
                }
            }
        }
    }
}

/// Снять рисунок надписи с атласа шрифта.
fn rasterize(info: &TextLayoutInfo, images: &Assets<Image>, color: Color, sf: f32) -> Option<(usize, usize, Vec<u8>)> {
    let (w, h) = (info.size.x.ceil() as usize + PAD * 2, info.size.y.ceil() as usize + PAD * 2);
    if info.glyphs.is_empty() || w > 2048 || h > 512 {
        return None;
    }
    let mut mask = vec![0u8; w * h];
    for g in &info.glyphs {
        let atlas = images.get(g.atlas_info.texture)?;
        let (data, aw) = (atlas.data.as_ref()?, atlas.width() as usize);
        let r = g.atlas_info.rect;
        let at = (g.position - r.size() * 0.5).round().as_ivec2() + PAD as i32;
        for y in 0..r.height() as i32 {
            for x in 0..r.width() as i32 {
                let (tx, ty) = (at.x + x, at.y + y);
                let from = ((r.min.y as i32 + y) as usize * aw + (r.min.x as i32 + x) as usize) * 4 + 3;
                if tx >= 0 && ty >= 0 && tx < w as i32 && ty < h as i32 {
                    let to = &mut mask[ty as usize * w + tx as usize];
                    *to = (*to).max(data.get(from).copied().unwrap_or(0));
                }
            }
        }
    }
    let c = color.to_srgba().to_u8_array();
    let (sx, sy) = ((1.5 * sf).round() as usize, (2.0 * sf).round() as usize);
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let ink = f32::from(mask[y * w + x]) / 255.0;
            let dark = if x >= sx && y >= sy { f32::from(mask[(y - sy) * w + x - sx]) / 255.0 * 0.75 } else { 0.0 };
            let a = ink + dark * (1.0 - ink);
            let i = (y * w + x) * 4;
            for k in 0..3 {
                out[i + k] = (f32::from(c[k]) * ink / a.max(1e-3)) as u8;
            }
            out[i + 3] = (a * 255.0) as u8;
        }
    }
    Some((w, h, out))
}

/// Место под надпись в окне паузы.
pub(super) fn slot(p: &mut ChildSpawnerCommands, f: &Fonts) {
    p.spawn((
        NoteBox,
        Node { width: Val::Percent(100.0), height: Val::Px(0.0), margin: UiRect::top(Val::Px(-GAP)), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
    ))
    .with_children(|b| {
        b.spawn((NoteText, Text::new(""), crate::lang::Verbatim, tfont(f, 18.0), TextColor(Color::NONE)));
    });
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn note(
    mut commands: Commands,
    time: Res<Time<Real>>,
    screen: Res<Screen>,
    settings: Res<Settings>,
    mut msg: ResMut<MenuMsg>,
    mut st: Local<Note>,
    mut images: ResMut<Assets<Image>>,
    mut place: Query<(Entity, &mut Node), With<NoteBox>>,
    mut text: Query<(&mut Text, &mut TextColor, &TextLayoutInfo, &ComputedNode), With<NoteText>>,
    shown: Query<Entity, With<NoteImage>>,
) {
    if *screen != Screen::Pause {
        if !msg.0.is_empty() {
            msg.0.clear();
        }
        *st = Note::default();
        return;
    }
    if !msg.0.is_empty() {
        // Сохранили ещё раз, пока надпись на экране, — она просто держится дольше.
        let ready = st.t.and_then(phase).map_or(0.0, |(_, k)| k);
        let same = st.text == msg.0;
        st.t = Some(match st.t {
            Some(t) if same && t < OPEN => t,
            Some(_) if same => OPEN + PIXELS * ready,
            _ => 0.0,
        });
        if !same {
            st.art = None;
        }
        st.text = std::mem::take(&mut msg.0);
    }
    let Some(t) = st.t else {
        return;
    };
    let (Ok((place, mut node)), Ok((mut label, mut ink, info, computed))) = (place.single_mut(), text.single_mut()) else {
        return;
    };
    let t = t + time.delta_secs().min(1.0 / 30.0);
    let Some((open, k)) = phase(t) else {
        node.height = Val::Px(0.0);
        node.margin = UiRect::top(Val::Px(-GAP));
        for e in &shown {
            commands.entity(e).despawn();
        }
        *st = Note::default();
        return;
    };
    st.t = Some(t);
    let open = if settings.ui_motion { open } else { 1.0 };
    node.height = Val::Px(HEIGHT * open);
    node.margin = UiRect::top(Val::Px(-GAP * (1.0 - open)));
    let want = crate::lang::tr(&st.text).to_string();
    let color = if st.text == "Игра сохранена" { Color::srgb(0.6, 1.0, 0.6) } else { FAIL };
    if label.0 != want {
        // Буквы будут готовы в конце этого кадра.
        label.0 = want;
        return;
    }
    if !settings.ui_motion {
        ink.set_if_neq(TextColor(color));
        return;
    }
    let sf = computed.inverse_scale_factor().recip();
    if st.art.is_none() && k > 0.0 {
        let Some((w, h, data)) = rasterize(info, &images, color, sf) else {
            return;
        };
        let image = images.add(crate::death_system::pixel_image(w as u32, h as u32, vec![0; w * h * 4]));
        st.art = Some(Art { size: (w, h), data, cell: ((2.0 * sf).round() as usize).max(2), image });
    }
    let Some(art) = &st.art else {
        return;
    };
    if shown.is_empty() {
        let size = Vec2::new(art.size.0 as f32, art.size.1 as f32) / sf;
        commands.entity(place).with_children(|b| {
            b.spawn((
                NoteImage,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(50.0),
                    top: Val::Percent(50.0),
                    margin: UiRect { left: Val::Px(-size.x * 0.5), top: Val::Px(-size.y * 0.5), ..default() },
                    width: Val::Px(size.x),
                    height: Val::Px(size.y),
                    ..default()
                },
                ImageNode { image: art.image.clone(), image_mode: NodeImageMode::Stretch, ..default() },
            ));
        });
    }
    if let Some(mut img) = images.get_mut(&art.image)
        && let Some(data) = img.data.as_mut()
    {
        paint(data, art, k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_note_opens_assembles_and_goes_back() {
        assert_eq!(phase(0.0), Some((0.0, 0.0)));
        assert_eq!(phase(OPEN), Some((1.0, 0.0)), "сначала окно, потом надпись");
        assert_eq!(phase(OPEN + PIXELS + HOLD * 0.5), Some((1.0, 1.0)));
        assert_eq!(phase(10.0), None);
        let mut last = (0.0, 0.0);
        for i in 0..400 {
            let now = phase(i as f32 / 120.0).unwrap_or((0.0, 0.0));
            assert!((now.0 - last.0 as f32).abs() < 0.1 && (now.1 - last.1 as f32).abs() < 0.1, "без скачков");
            last = now;
        }
        let art = Art { size: (40, 12), data: [9, 200, 9, 255].repeat(480), cell: 2, image: default() };
        let mut out = vec![0; 40 * 12 * 4];
        paint(&mut out, &art, 0.0);
        assert!(out.iter().all(|v| *v == 0));
        paint(&mut out, &art, 1.0);
        assert_eq!(out, art.data, "собрана точно");
    }
}
