//! Раскладка интерфейса только при переменах (замер 2026-12-19).
//!
//! `ui_layout_system` Bevy каждый кадр обходит все узлы, даже когда ничего не поменялось: у нас их около
//! 2800 (инвентарь, каталог, карта, КПК — закрытые окна тоже живут), это 0,8 мс на кадр. Условие ниже
//! смотрит на всё, что раскладка читает, и пропускает её в спокойные кадры. Перемены не теряются:
//! отметки времени у раскладки свои, следующий запуск увидит всё, что было с прошлого.

use bevy::prelude::*;
use bevy::text::{EmSize, RemSize};
use bevy::ui::{ComputedUiRenderTargetInfo, ContentSize, FixedNode, IgnoreScroll, LayoutConfig, UiSystems};

type Moved = Or<(
    Or<(Changed<Node>, Changed<ScrollPosition>, Changed<ContentSize>)>,
    Or<(Changed<ComputedUiRenderTargetInfo>, Changed<EmSize>, Changed<Children>, Changed<ChildOf>)>,
    Or<(Changed<Outline>, Changed<LayoutConfig>, Changed<IgnoreScroll>, Changed<FixedNode>)>,
)>;

#[allow(clippy::type_complexity)]
fn changed(
    moved: Query<(), (With<Node>, Moved)>,
    turned: Query<(), (With<Node>, Changed<UiTransform>)>,
    rem: Option<Res<RemSize>>,
    mut gone: (RemovedComponents<Node>, RemovedComponents<Children>, RemovedComponents<Outline>, RemovedComponents<ScrollPosition>, RemovedComponents<ChildOf>),
    mut rest: Local<u8>,
) -> bool {
    let removed = gone.0.read().count() + gone.1.read().count() + gone.2.read().count() + gone.3.read().count() + gone.4.read().count() > 0;
    if removed || !moved.is_empty() || rem.is_some_and(|r| r.is_changed()) {
        // Ещё два кадра после перемены: размеры текста и картинок доходят до раскладки не сразу.
        *rest = 3;
    } else if !turned.is_empty() {
        // Поворот и масштаб размеров не меняют: хватает одного прохода.
        *rest = (*rest).max(1);
    }
    let run = *rest > 0;
    *rest = rest.saturating_sub(1);
    run
}

pub struct UiIdlePlugin;

impl Plugin for UiIdlePlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(PostUpdate, UiSystems::Layout.run_if(changed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource, Default)]
    struct Runs(u32);

    /// Без перемен раскладка отдыхает; правка узла, новый и удалённый ребёнок её будят.
    #[test]
    fn layout_runs_only_after_changes() {
        let mut app = App::new();
        app.init_resource::<Runs>().add_systems(Update, (|mut r: ResMut<Runs>| r.0 += 1).run_if(changed));
        let root = app.world_mut().spawn(Node::default()).id();
        let runs = |app: &mut App, n: usize| {
            let was = app.world().resource::<Runs>().0;
            (0..n).for_each(|_| app.update());
            app.world().resource::<Runs>().0 - was
        };
        assert_eq!(runs(&mut app, 10), 3);
        assert_eq!(runs(&mut app, 10), 0);
        app.world_mut().get_mut::<Node>(root).unwrap().left = Val::Px(4.0);
        assert_eq!(runs(&mut app, 10), 3);
        app.world_mut().get_mut::<UiTransform>(root).unwrap().scale = Vec2::splat(1.1);
        assert_eq!(runs(&mut app, 10), 1);
        let child = app.world_mut().spawn((Node::default(), ChildOf(root))).id();
        assert!(runs(&mut app, 10) > 0 && runs(&mut app, 5) == 0);
        app.world_mut().entity_mut(child).despawn();
        assert!(runs(&mut app, 10) > 0);
    }
}
