//! Субтитры звуков: правый нижний угол поверх всего интерфейса, включаются в «Настройки → Звук».
//!
//! Своего звука нет: `sound::play` сообщает о каждом запущенном звуке (`Captions::sound`, с сущностью
//! проигрывателя), `sound::ambient` — о слышной петле (`Captions::hold`, каждый кадр). Строка держится,
//! пока звучит её звук (жива сущность `AudioPlayer` / петлю держат), потом медленно гаснет.
//! Стрелки < и > — с какой стороны звук относительно взгляда игрока; звук у самого игрока — без стрелок.

use bevy::prelude::*;

/// Сколько строк сразу; новая вытесняет самую старую.
const MAX_LINES: usize = 5;
/// За сколько секунд строка гаснет после конца звука.
const FADE: f32 = 3.0;
/// Если сущность звука так и не появилась (звук не запустился), через сколько считать его кончившимся.
const NEVER_STARTED: f32 = 0.5;
/// Ближе этого звук считается «у игрока», м.
const NEAR: f32 = 0.8;
/// Сколько бокового смещения (доля от направления на звук) нужно для стрелки: ~12° от взгляда
/// (было 0,35 ≈ 20°, и стрелку почти не видели, 2026-12-12).
const SIDE: f32 = 0.2;
/// Поверх всего игрового интерфейса; выше только предупреждение и заставка при запуске (звуков там нет).
const Z: i32 = i32::MAX - 2;

struct Line {
    text: &'static str,
    at: Option<Vec3>,
    /// Проигрыватель разового звука.
    sound: Option<Entity>,
    /// Сущность звука уже была замечена живой.
    seen: bool,
    /// Петля держит строку в этом кадре.
    held: bool,
    /// Секунд с запуска звука.
    age: f32,
    /// Секунд с конца звука (0 — ещё звучит).
    fade: f32,
}

/// Строки субтитров. Пишут `sound::play` и `sound::ambient`.
#[derive(Resource, Default)]
pub struct Captions(Vec<Line>);

impl Captions {
    /// Запущен разовый звук с проигрывателем `e`.
    pub fn sound(&mut self, text: &'static str, at: Option<Vec3>, e: Entity) {
        let l = self.line(text);
        l.at = at;
        l.sound = Some(e);
        l.seen = false;
        l.age = 0.0;
        l.fade = 0.0;
    }

    /// Петля слышна в этом кадре.
    pub fn hold(&mut self, text: &'static str, at: Option<Vec3>) {
        let l = self.line(text);
        l.at = at;
        l.held = true;
        l.fade = 0.0;
    }

    /// Строка с этим текстом: та же поднимается вниз (самая новая), иначе новая.
    fn line(&mut self, text: &'static str) -> &mut Line {
        let line = match self.0.iter().position(|l| l.text == text) {
            Some(i) => self.0.remove(i),
            None => Line { text, at: None, sound: None, seen: false, held: false, age: 0.0, fade: 0.0 },
        };
        if self.0.len() >= MAX_LINES {
            self.0.remove(0);
        }
        self.0.push(line);
        self.0.last_mut().expect("just pushed")
    }
}

/// Стрелка: −1 слева, 0 впереди/сзади или у игрока, 1 справа.
fn side(me: &Transform, at: Vec3) -> i8 {
    let to = (at - me.translation).xz();
    if to.length() < NEAR {
        return 0;
    }
    let right = (me.rotation * Vec3::X).xz().normalize_or_zero();
    let s = to.normalize().dot(right);
    if s > SIDE {
        1
    } else if s < -SIDE {
        -1
    } else {
        0
    }
}

#[derive(Component)]
struct Root;

#[derive(Component)]
struct Row(usize);

/// 0 — стрелка влево, 1 — текст, 2 — стрелка вправо.
#[derive(Component)]
struct Part(u8);

pub struct SubtitlesPlugin;

impl Plugin for SubtitlesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Captions>().add_systems(Startup, spawn).add_systems(PostUpdate, (tick, show).chain());
    }
}

const TEXT: Color = Color::srgb(0.90, 0.90, 0.90);
const ARROW: Color = Color::srgb(1.0, 0.90, 0.55);
const BACK: f32 = 0.62;

fn spawn(mut commands: Commands, fonts: Res<crate::style::Fonts>) {
    commands
        .spawn((
            Root,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(14.0),
                bottom: Val::Px(14.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexEnd,
                row_gap: Val::Px(3.0),
                ..default()
            },
            GlobalZIndex(Z),
            Pickable::IGNORE,
            Visibility::Hidden,
        ))
        .with_children(|col| {
            for i in 0..MAX_LINES {
                col.spawn((
                    Row(i),
                    Node {
                        min_width: Val::Px(190.0),
                        justify_content: JustifyContent::SpaceBetween,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(10.0),
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        display: Display::None,
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.0, 0.0, 0.0, BACK)),
                    Pickable::IGNORE,
                ))
                .with_children(|r| {
                    for (k, t) in ["<", "", ">"].into_iter().enumerate() {
                        let size = if k == 1 { 15.0 } else { 19.0 };
                        r.spawn((Part(k as u8), Text::new(t), fonts.text(size), TextColor(if k == 1 { TEXT } else { ARROW }), Pickable::IGNORE));
                    }
                });
            }
        });
}

/// Конец звуков и угасание.
fn tick(
    time: Res<Time>,
    settings: Res<crate::save::Settings>,
    mut captions: ResMut<Captions>,
    alive: Query<(), crate::sound::Sounding>,
) {
    // Во время титров все звуки, кроме песни, заглушены (`ending::hush`): подписывать нечего.
    // В терминале смерти и создания мира тоже тишина (правка 2026-12-16).
    if !settings.subtitles || crate::sector::ending::playing() || crate::death_system::hushed() {
        captions.0.clear();
        return;
    }
    let dt = time.delta_secs();
    for l in &mut captions.0 {
        l.age += dt;
        let sounding = match l.sound {
            Some(e) if alive.contains(e) => {
                l.seen = true;
                true
            }
            Some(_) => !l.seen && l.age < NEVER_STARTED,
            None => false,
        } || l.held;
        l.held = false;
        if sounding {
            l.fade = 0.0;
        } else {
            l.fade += dt;
        }
    }
    captions.0.retain(|l| l.fade < FADE);
}

#[allow(clippy::type_complexity)]
fn show(
    settings: Res<crate::save::Settings>,
    screen: Res<crate::menu::Screen>,
    captions: Res<Captions>,
    player: Query<&Transform, With<crate::player::Player>>,
    mut root: Query<&mut Visibility, With<Root>>,
    mut rows: Query<(&Row, &mut Node, &mut BackgroundColor, &Children)>,
    mut parts: Query<(&Part, &mut Text, &mut TextColor)>,
) {
    let on = settings.subtitles && *screen == crate::menu::Screen::Playing && !captions.0.is_empty();
    if let Ok(mut v) = root.single_mut() {
        let want = if on { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            *v = want;
        }
    }
    if !on {
        return;
    }
    let me = player.single().ok();
    for (row, mut node, mut back, children) in &mut rows {
        let Some(l) = captions.0.get(row.0) else {
            if node.display != Display::None {
                node.display = Display::None;
            }
            continue;
        };
        if node.display != Display::Flex {
            node.display = Display::Flex;
        }
        // Медленное угасание: сначала почти незаметно, к концу быстрее.
        let a = (1.0 - l.fade / FADE).clamp(0.0, 1.0).powf(0.7);
        back.0 = Color::srgba(0.0, 0.0, 0.0, BACK * a);
        let dir = match (l.at, me) {
            (Some(at), Some(me)) => side(me, at),
            _ => 0,
        };
        for &c in children {
            let Ok((part, mut text, mut color)) = parts.get_mut(c) else {
                continue;
            };
            match part.0 {
                1 => {
                    if text.0 != l.text {
                        text.0 = l.text.to_string();
                    }
                    color.0 = TEXT.with_alpha(a);
                }
                k => {
                    // Невидимая стрелка оставляет место: текст не прыгает, когда звук обходит игрока.
                    let shown = (k == 0 && dir < 0) || (k == 2 && dir > 0);
                    color.0 = ARROW.with_alpha(if shown { a } else { 0.0 });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn me() -> Transform {
        Transform::default()
    }

    #[test]
    fn arrows_follow_where_the_player_looks() {
        // Взгляд по −Z: справа +X.
        assert_eq!(side(&me(), Vec3::new(10.0, 0.0, 0.0)), 1);
        assert_eq!(side(&me(), Vec3::new(-10.0, 0.0, 0.0)), -1);
        assert_eq!(side(&me(), Vec3::new(0.0, 0.0, -10.0)), 0);
        assert_eq!(side(&me(), Vec3::new(0.3, 0.0, 0.3)), 0, "у самого игрока стрелки нет");
        // Повернулся налево на 90°: звук с +X теперь за спиной, а звук с −Z — справа.
        let turned = Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        assert_eq!(side(&turned, Vec3::new(0.0, 0.0, -10.0)), 1);
        assert_eq!(side(&turned, Vec3::new(0.0, 0.0, 10.0)), -1);
    }

    #[test]
    fn same_sound_refreshes_one_line_and_old_lines_drop() {
        let mut c = Captions::default();
        let e = Entity::PLACEHOLDER;
        c.sound("А", None, e);
        c.sound("Б", None, e);
        c.sound("А", None, e);
        assert_eq!(c.0.iter().map(|l| l.text).collect::<Vec<_>>(), ["Б", "А"]);
        for t in ["1", "2", "3", "4", "5"] {
            c.sound(t, None, e);
        }
        assert_eq!(c.0.len(), MAX_LINES);
        assert_eq!(c.0.last().map(|l| l.text), Some("5"));
    }

    use bevy::ecs::system::RunSystemOnce;
    use std::time::Duration;

    fn world(on: bool) -> World {
        let mut w = World::new();
        w.insert_resource(crate::save::Settings { subtitles: on, ..Default::default() });
        w.init_resource::<Captions>();
        w.insert_resource(Time::<()>::default());
        w
    }

    /// Пройти `secs` секунд одним кадром `tick`.
    fn step(w: &mut World, secs: f32) {
        w.resource_mut::<Time>().advance_by(Duration::from_secs_f32(secs));
        w.run_system_once(tick).expect("tick");
    }

    fn texts(w: &World) -> Vec<&'static str> {
        w.resource::<Captions>().0.iter().map(|l| l.text).collect()
    }

    fn fade(w: &World, text: &str) -> f32 {
        w.resource::<Captions>().0.iter().find(|l| l.text == text).map_or(f32::NAN, |l| l.fade)
    }

    fn player(w: &mut World) -> Entity {
        w.spawn(AudioPlayer::<AudioSource>(Handle::default())).id()
    }

    #[test]
    fn line_stays_while_sound_plays_then_fades_slowly() {
        let mut w = world(true);
        let e = player(&mut w);
        w.resource_mut::<Captions>().sound("А", Some(Vec3::X * 5.0), e);
        for _ in 0..5 {
            step(&mut w, 1.0);
        }
        assert_eq!(fade(&w, "А"), 0.0, "звук ещё играет — строка не гаснет");
        w.despawn(e);
        step(&mut w, 1.0);
        assert!((fade(&w, "А") - 1.0).abs() < 1e-4, "после конца звука гаснет");
        step(&mut w, 1.5);
        assert_eq!(texts(&w), ["А"], "гаснет не сразу");
        step(&mut w, 0.6);
        assert!(texts(&w).is_empty(), "погасла через FADE");
    }

    #[test]
    fn sound_that_never_started_fades_on_its_own() {
        let mut w = world(true);
        let e = w.spawn_empty().id();
        w.despawn(e);
        w.resource_mut::<Captions>().sound("Б", None, e);
        step(&mut w, 0.2);
        assert_eq!(fade(&w, "Б"), 0.0, "даём звуку время запуститься");
        for _ in 0..4 {
            step(&mut w, 0.2);
        }
        assert!(fade(&w, "Б") > 0.0, "не запустился — гаснет");
        for _ in 0..20 {
            step(&mut w, 0.2);
        }
        assert!(texts(&w).is_empty());
    }

    #[test]
    fn held_loop_is_one_line_and_fades_after_release() {
        let mut w = world(true);
        for _ in 0..30 {
            w.resource_mut::<Captions>().hold("Петля", None);
            step(&mut w, 0.1);
        }
        assert_eq!(texts(&w), ["Петля"], "держится одной строкой");
        assert_eq!(fade(&w, "Петля"), 0.0);
        step(&mut w, 0.1);
        assert!(fade(&w, "Петля") > 0.0, "отпустили — гаснет");
        for _ in 0..31 {
            step(&mut w, 0.1);
        }
        assert!(texts(&w).is_empty());
    }

    #[test]
    fn many_sounds_keep_the_line_limit_and_newest_at_bottom() {
        let mut w = world(true);
        for t in ["1", "2", "3", "4", "5", "6", "7", "8"] {
            let e = player(&mut w);
            w.resource_mut::<Captions>().sound(t, None, e);
        }
        // Тот же звук много раз подряд — одна строка, остальные не вытесняет.
        for _ in 0..10 {
            let e = player(&mut w);
            w.resource_mut::<Captions>().sound("8", None, e);
        }
        step(&mut w, 0.1);
        assert_eq!(texts(&w), ["4", "5", "6", "7", "8"]);
    }

    #[test]
    fn off_by_default_and_off_shows_nothing() {
        assert!(!crate::save::Settings::default().subtitles, "по умолчанию выключены");
        let mut w = world(false);
        w.resource_mut::<Captions>().hold("Петля", None);
        step(&mut w, 0.1);
        assert!(texts(&w).is_empty());
    }
}
