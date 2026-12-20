//! Чтение знаков на плитах (`reads`, записки 101–109): знаки всплывают перед экраном, по очереди
//! вычерчиваются светом, дышат, а под ними КПК по буквам разбирает перевод.
//!
//! Открывает и закрывает `wrecks::NoteUi` (E или Esc), здесь только вид. Рисунок знака — картинка `N`×`N`:
//! у каждой точки заранее посчитаны яркость и момент, когда до неё дойдёт «перо» (`Ink`), в кадре
//! обновляются только знаки, которые ещё пишутся.

use super::runes::rune;
use crate::underwater::{data::note_text, wrecks::NoteUi};
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// Записки-плиты.
pub fn carved(note: u8) -> bool {
    (101..=109).contains(&note)
}

const N: usize = 44;
/// Сторона знака на экране (клетка картинки — 2 точки), знаков в ряду.
const SIDE: f32 = 88.0;
const COUNT: usize = 7;
/// Знаки появляются через столько секунд, вылетают и пишутся столько.
const STEP: f32 = 0.16;
const FLY: f32 = 0.55;
const WRITE: f32 = 0.8;
/// Когда начинается текст, букв в секунду, за сколько всё тает.
const TEXT_AT: f32 = 1.5;
const SPEED: f32 = 42.0;
const OUT: f32 = 0.28;

/// Яркость точки и доля письма, на которой она зажигается.
type Ink = Vec<(f32, f32)>;

fn ink(seed: u64) -> Ink {
    let r = rune(seed);
    let total: f32 = r.strokes.iter().flat_map(|s| s.windows(2)).map(|w| w[0].distance(w[1])).sum::<f32>().max(0.1);
    let to = |p: Vec2| Vec2::new(p.x, -p.y) * (N as f32 * 0.33) + Vec2::splat(N as f32 * 0.5 - 0.5);
    let mut segs: Vec<(Vec2, Vec2, f32, f32)> = Vec::new();
    let mut len = 0.0;
    for w in r.strokes.iter().flat_map(|s| s.windows(2)) {
        let l = w[0].distance(w[1]) / total;
        segs.push((to(w[0]), to(w[1]), len, l));
        len += l;
    }
    segs.extend(r.dots.iter().map(|p| (to(*p), to(*p), 1.0, 0.0)));
    (0..N * N)
        .map(|i| {
            let p = Vec2::new((i % N) as f32, (i / N) as f32);
            let mut best = (f32::MAX, 0.0);
            for (a, b, t0, l) in &segs {
                let ab = *b - *a;
                let k = if ab.length_squared() > 1e-6 { ((p - *a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
                let d = p.distance(*a + ab * k);
                if d < best.0 {
                    best = (d, t0 + l * k);
                }
            }
            // Плотная черта и мягкий ореол вокруг неё.
            let core = (1.6 - best.0).clamp(0.0, 1.0);
            let halo = 0.42 * (-(best.0 - 1.0).max(0.0) / 2.6).exp();
            let edge = p.x.min(p.y).min(N as f32 - 1.0 - p.x.max(p.y));
            ((core + halo * (edge / 4.0).clamp(0.0, 1.0)).min(1.4), best.1)
        })
        .collect()
}

/// Картинка знака, написанного на долю `t` (у самого пера ярче).
fn paint(ink: &Ink, t: f32, out: &mut [u8]) {
    for ((k, at), px) in ink.iter().zip(out.chunks_exact_mut(4)) {
        let on = if t >= 1.0 { 1.0 } else { ((t - at) * 14.0).clamp(0.0, 1.0) };
        let pen = if t < 1.0 { 1.0 + 1.4 * (1.0 - (t - at).abs() * 12.0).clamp(0.0, 1.0) } else { 1.0 };
        let k = k * on * pen;
        let white = (k - 0.75).clamp(0.0, 1.0);
        px[0] = ((0.26 + 0.74 * white) * 255.0) as u8;
        px[1] = ((0.94 + 0.06 * white) * 255.0) as u8;
        px[2] = ((0.82 + 0.18 * white) * 255.0) as u8;
        px[3] = (k.min(1.0) * 255.0) as u8;
    }
}

#[derive(Component)]
pub struct Root {
    note: u8,
    t: f32,
    closing: f32,
}

#[derive(Component)]
pub struct RuneImage {
    k: usize,
    ink: Ink,
    image: Handle<Image>,
    done: bool,
}

/// Текст: что видно и чего ещё нет (место под него уже занято, строки не прыгают).
#[derive(Component)]
pub struct Body(Vec<char>);
#[derive(Component)]
pub struct Rest;
/// Что тает вместе с окном: полная прозрачность.
#[derive(Component)]
pub struct Fades(f32);

pub fn open(mut commands: Commands, ui: Res<NoteUi>, fonts: Res<crate::style::Fonts>, mut images: ResMut<Assets<Image>>, mut roots: Query<(Entity, &mut Root)>) {
    if !ui.is_changed() {
        return;
    }
    let want = ui.shown().filter(|n| carved(*n));
    let mut have = false;
    for (_, mut r) in &mut roots {
        if want == Some(r.note) && r.closing == 0.0 {
            have = true;
        } else if r.closing == 0.0 {
            r.closing = 0.001;
        }
    }
    let Some(note) = want.filter(|_| !have) else { return };
    crate::sound::play_here(crate::sound::SfxId::Eerie);
    let full = crate::lang::tr(note_text(note).unwrap_or_default()).to_string();
    let (head, quote) = full.split_once("\n\n").unwrap_or(("", &full));
    let aqua = Color::srgb(0.62, 1.0, 0.90);
    commands
        .spawn((
            Root { note, t: 0.0, closing: 0.0 },
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, justify_content: JustifyContent::Center, row_gap: Val::Px(18.0), ..default() },
            BackgroundColor(Color::NONE),
            Fades(0.66),
            GlobalZIndex(60),
            Pickable::IGNORE,
        ))
        .with_children(|c| {
            c.spawn(Node { column_gap: Val::Px(10.0), margin: UiRect::bottom(Val::Px(14.0)), ..default() }).with_children(|row| {
                for k in 0..COUNT {
                    let size = Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 1 };
                    let mut img = Image::new_fill(size, TextureDimension::D2, &[0; 4], TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::default());
                    img.sampler = ImageSampler::nearest();
                    let image = images.add(img);
                    // Первые три знака — те же, что светятся на плите.
                    let ink = ink(note as u64 * 31 + k as u64);
                    row.spawn((RuneImage { k, ink, image: image.clone(), done: false }, Node { width: Val::Px(SIDE), height: Val::Px(SIDE), ..default() }, ImageNode::new(image), UiTransform::default()));
                }
            });
            c.spawn((Text::new(head.to_string()), crate::lang::Verbatim, fonts.text(15.0), TextColor(Color::srgb(0.45, 0.68, 0.64)), TextLayout { justify: Justify::Center, ..default() }, Fades(1.0)));
            c.spawn((Body(quote.chars().collect()), Text::new(""), crate::lang::Verbatim, fonts.text(23.0), TextColor(aqua), TextLayout { justify: Justify::Center, ..default() }, Node { max_width: Val::Px(820.0), ..default() }, Fades(1.0)))
                .with_child((Rest, TextSpan::new(quote.to_string()), crate::lang::Verbatim, fonts.text(23.0), TextColor(aqua.with_alpha(0.0))));
            c.spawn((Text::new("E или Esc — закрыть"), fonts.text(14.0), TextColor(Color::srgb(0.42, 0.52, 0.52)), Node { margin: UiRect::top(Val::Px(10.0)), ..default() }, Fades(1.0)));
        });
}

fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn animate(
    mut commands: Commands,
    time: Res<Time>,
    mut images: ResMut<Assets<Image>>,
    mut roots: Query<(Entity, &mut Root)>,
    parents: Query<&ChildOf>,
    mut runes: Query<(Entity, &mut RuneImage, &mut UiTransform, &mut ImageNode)>,
    mut body: Query<(Entity, &Body, &mut Text)>,
    mut rest: Query<(Entity, &mut TextSpan), With<Rest>>,
    mut fades: Query<(Entity, &Fades, Option<&mut TextColor>, Option<&mut BackgroundColor>)>,
) {
    if roots.is_empty() {
        return;
    }
    let dt = time.delta_secs().min(0.05);
    for (root, mut r) in &mut roots {
        let was = r.t;
        r.t += dt;
        if r.closing > 0.0 {
            r.closing += dt;
            if r.closing > OUT {
                commands.entity(root).despawn();
                continue;
            }
        }
        let t = r.t;
        let left = 1.0 - ease(r.closing / OUT);
        let mine = |e: Entity| e == root || parents.iter_ancestors(e).any(|a| a == root);
        for (e, mut ru, mut tf, mut node) in &mut runes {
            if !mine(e) {
                continue;
            }
            let k = ru.k as f32;
            let start = k * STEP;
            let fly = ease((t - start) / FLY);
            // Прилетает из глубины со своей стороны, закрываясь — расходится и тает.
            let a = k * 2.4 + 0.7;
            let far = Vec2::new(a.cos() * 190.0, a.sin() * 130.0) * (1.0 - fly);
            let sway = Vec2::new((t * 0.9 + k * 1.3).sin() * 2.0, (t * 1.3 + k * 0.9).sin() * 5.0);
            let at = far + sway + Vec2::new((k - (COUNT - 1) as f32 * 0.5) * 16.0, -24.0) * (1.0 - left);
            tf.translation = Val2::px(at.x, at.y);
            tf.scale = Vec2::splat(0.35 + 0.65 * fly + 0.3 * (1.0 - left));
            tf.rotation = Rot2::radians((1.0 - fly) * (a * 3.0).sin() * 0.9);
            let pulse = 0.86 + 0.14 * (t * 2.1 + k * 0.8).sin();
            node.color = Color::WHITE.with_alpha(fly * left * pulse);
            if !ru.done {
                let w = (t - start - FLY * 0.45) / WRITE;
                if w > 0.0 {
                    ru.done = w >= 1.0;
                    if let Some(mut img) = images.get_mut(&ru.image)
                        && let Some(data) = img.data.as_mut()
                    {
                        paint(&ru.ink, w, data);
                    }
                }
            }
            if was < start + 0.1 && t >= start + 0.1 {
                crate::sound::play_here(crate::sound::SfxId::PdaText);
            }
        }
        for (e, b, mut text) in &mut body {
            if !mine(e) {
                continue;
            }
            let n = (((t - TEXT_AT) * SPEED).max(0.0) as usize).min(b.0.len());
            let shown: String = b.0[..n].iter().collect();
            if text.0 != shown {
                text.0 = shown;
                crate::sound::play_every(crate::sound::SfxId::PdaText, 0.075);
                for (s, mut span) in &mut rest {
                    if mine(s) {
                        span.0 = b.0[n..].iter().collect();
                    }
                }
            }
        }
        let seen = left * ease(t / 0.4);
        for (e, f, text, bg) in &mut fades {
            if !mine(e) {
                continue;
            }
            if let Some(mut c) = text {
                let want = c.0.with_alpha(f.0 * seen);
                c.set_if_neq(TextColor(want));
            } else if let Some(mut c) = bg {
                c.set_if_neq(BackgroundColor(Color::srgba(0.005, 0.02, 0.03, f.0 * seen)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Пока не пишут — пусто, в конце знак виден целиком и ярко.
    #[test]
    fn rune_is_written_stroke_by_stroke() {
        for seed in 3131..3140 {
            let i = ink(seed);
            let mut px = vec![0u8; N * N * 4];
            let mut lit = |t: f32| {
                paint(&i, t, &mut px);
                px.chunks_exact(4).filter(|p| p[3] > 200).count()
            };
            let (none, half, all) = (lit(0.0), lit(0.5), lit(1.0));
            assert!(none < 6 && half > 8 && all > half && all > 60, "{seed}: {none} {half} {all}");
        }
    }
}
