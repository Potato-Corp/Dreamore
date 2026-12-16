//! Плавная смена окон меню (Prerelease 5, этап 8): старое окно тает, новое проступает.
//!
//! У интерфейса Bevy нет общей прозрачности окна, поэтому `Fade` на корне множит прозрачность всех
//! цветов внутри: фон, градиенты, рамки, тени, текст, картинки и материалы кнопок и логотипа.
//! Исходные цвета помнит `Base`: когда переход кончился, они возвращаются точно. Уходящее окно
//! на мышь не отвечает (`menu::rebuild` снимает с него действия) и удаляется само.
//! Выключается вместе с «Живым интерфейсом».

use crate::ui_fx::{ButtonMaterial, FxPlate, TitleMaterial};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::ui::UiSystems;

/// Сколько окно проступает и сколько тает, с.
pub const IN_SECS: f32 = 0.20;
pub const OUT_SECS: f32 = 0.16;

/// Переход окна: `t` — насколько оно видно сейчас (0..1).
#[derive(Component, Clone, Copy, Debug)]
pub struct Fade {
    pub t: f32,
    out: bool,
}

impl Fade {
    pub fn show(t: f32) -> Self {
        Self { t, out: false }
    }

    pub fn hide(t: f32) -> Self {
        Self { t, out: true }
    }

    /// Шаг перехода. `true` — закончился.
    fn step(&mut self, dt: f32) -> bool {
        // Долгий кадр (строится мир) не должен съесть весь переход.
        let dt = dt.min(1.0 / 30.0);
        self.t = if self.out { self.t - dt / OUT_SECS } else { self.t + dt / IN_SECS }.clamp(0.0, 1.0);
        self.t == if self.out { 0.0 } else { 1.0 }
    }
}

/// Сглаживание: без рывка в начале и в конце.
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Исходные цвета узла.
#[derive(Default)]
struct Base {
    back: Option<Color>,
    gradient: Option<BackgroundGradient>,
    border: Option<BorderColor>,
    outline: Option<Color>,
    shadow: Option<BoxShadow>,
    text: Option<Color>,
    text_shadow: Option<Color>,
    image: Option<Color>,
}

type Paint = (
    Option<&'static mut BackgroundColor>,
    Option<&'static mut BackgroundGradient>,
    Option<&'static mut BorderColor>,
    Option<&'static mut Outline>,
    Option<&'static mut BoxShadow>,
    Option<&'static mut TextColor>,
    Option<&'static mut TextShadow>,
    Option<&'static mut ImageNode>,
);

fn dim(c: Color, k: f32) -> Color {
    c.with_alpha(c.alpha() * k)
}

fn dim_gradient(g: &BackgroundGradient, k: f32) -> BackgroundGradient {
    let mut g = g.clone();
    for part in &mut g.0 {
        match part {
            Gradient::Linear(l) => l.stops.iter_mut().for_each(|s| s.color = dim(s.color, k)),
            Gradient::Radial(r) => r.stops.iter_mut().for_each(|s| s.color = dim(s.color, k)),
            Gradient::Conic(c) => c.stops.iter_mut().for_each(|s| s.color = dim(s.color, k)),
        }
    }
    g
}

pub struct UiFadePlugin;

impl Plugin for UiFadePlugin {
    fn build(&self, app: &mut App) {
        // После пластин кнопок (`ui_fx::attach`): они появляются в том же кадре, что и окно.
        app.add_systems(PostUpdate, run.after(crate::ui_fx::PlatesReady).before(UiSystems::Prepare).before(bevy::asset::AssetEventSystems));
    }
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut roots: Query<(Entity, &mut Fade)>,
    kids: Query<&Children>,
    mut paint: Query<Paint>,
    buttons: Query<&MaterialNode<ButtonMaterial>, With<FxPlate>>,
    titles: Query<&MaterialNode<TitleMaterial>, With<FxPlate>>,
    mut button_mats: ResMut<Assets<ButtonMaterial>>,
    mut title_mats: ResMut<Assets<TitleMaterial>>,
    mut base: Local<HashMap<Entity, Base>>,
) {
    if roots.is_empty() {
        base.clear();
        return;
    }
    for (root, mut fade) in &mut roots {
        let done = fade.step(time.delta_secs());
        if done && fade.out {
            commands.entity(root).despawn();
            continue;
        }
        let k = smooth(fade.t);
        for e in std::iter::once(root).chain(kids.iter_descendants(root)) {
            if let Ok((back, gradient, border, outline, shadow, text, text_shadow, image)) = paint.get_mut(e) {
                let b = base.entry(e).or_default();
                if let Some(mut c) = back {
                    let from = *b.back.get_or_insert(c.0);
                    // Прозрачный фон есть у каждого узла: его не трогаем.
                    if from.alpha() > 0.0 {
                        c.0 = dim(from, k);
                    }
                }
                if let Some(mut g) = gradient {
                    *g = dim_gradient(b.gradient.get_or_insert_with(|| g.clone()), k);
                }
                if let Some(mut c) = border {
                    let f = *b.border.get_or_insert(*c);
                    *c = BorderColor { top: dim(f.top, k), right: dim(f.right, k), bottom: dim(f.bottom, k), left: dim(f.left, k) };
                }
                if let Some(mut o) = outline {
                    o.color = dim(*b.outline.get_or_insert(o.color), k);
                }
                if let Some(mut s) = shadow {
                    let mut now = b.shadow.get_or_insert_with(|| s.clone()).clone();
                    now.0.iter_mut().for_each(|s| s.color = dim(s.color, k));
                    *s = now;
                }
                if let Some(mut c) = text {
                    c.0 = dim(*b.text.get_or_insert(c.0), k);
                }
                if let Some(mut s) = text_shadow {
                    s.color = dim(*b.text_shadow.get_or_insert(s.color), k);
                }
                if let Some(mut i) = image {
                    i.color = dim(*b.image.get_or_insert(i.color), k);
                }
            }
            if let Some(mut m) = buttons.get(e).ok().and_then(|h| button_mats.get_mut(&h.0)) {
                m.set_alpha(k);
            }
            if let Some(mut m) = titles.get(e).ok().and_then(|h| title_mats.get_mut(&h.0)) {
                m.set_alpha(k);
            }
            if done {
                base.remove(&e);
            }
        }
        if done {
            commands.entity(root).remove::<Fade>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_fade_goes_smoothly_and_returns_exact_colors() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default())).init_asset::<ButtonMaterial>().init_asset::<TitleMaterial>().add_systems(Update, run);
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_millis(16)));
        let color = Color::srgba(0.2, 0.4, 0.8, 0.37);
        let root = app.world_mut().spawn((Node::default(), BackgroundColor(color), Fade::show(0.0))).id();
        let text = app.world_mut().spawn((Text::new("а"), TextColor(Color::WHITE), ChildOf(root))).id();
        let mut last = -1.0;
        for _ in 0..40 {
            app.update();
            let a = app.world().get::<TextColor>(text).unwrap().0.alpha();
            assert!(a >= last, "только проступает: {last} → {a}");
            last = a;
        }
        assert!(app.world().get::<Fade>(root).is_none(), "переход кончился");
        assert_eq!(app.world().get::<BackgroundColor>(root).unwrap().0, color);
        assert_eq!(app.world().get::<TextColor>(text).unwrap().0, Color::WHITE);
        app.world_mut().entity_mut(root).insert(Fade::hide(1.0));
        app.update();
        app.update();
        app.update();
        let a = app.world().get::<TextColor>(text).unwrap().0.alpha();
        assert!(a > 0.0 && a < 1.0, "тает, а не исчезает: {a}");
        for _ in 0..20 {
            app.update();
        }
        assert!(app.world().get_entity(root).is_err() && app.world().get_entity(text).is_err(), "окно убрано целиком");
    }
}
