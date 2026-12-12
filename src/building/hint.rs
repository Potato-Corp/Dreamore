//! Подсказка под прицелом, пока в руке блок: какие кнопки сейчас работают.
//! «V — повернуть» у того, что крутится; у гнутого стекла — точки и отмена.
//! Двери и люки подсказывают «[E] открыть» сами, через `Interact`.

use bevy::prelude::*;

use super::placement::{Aim, CurveTool};

#[derive(Component)]
struct BuildHint;

pub fn plugin(app: &mut App) {
    app.add_systems(Update, show.after(super::placement::find));
}

/// Текст подсказки по прицелу; пусто — ничего не показывать.
pub fn text(aim: &Aim, curve_started: bool) -> &'static str {
    let Some(t) = &aim.target else { return "" };
    if curve_started {
        "V — другой угол · ЛКМ — отмена"
    } else if aim.mark {
        "ПКМ — первая точка"
    } else if t.part.block.turns() {
        "V — повернуть"
    } else {
        ""
    }
}

fn show(
    mut commands: Commands,
    aim: Res<Aim>,
    tool: Res<CurveTool>,
    fonts: Option<Res<crate::style::Fonts>>,
    mut q: Query<(&mut Text, &mut Visibility), With<BuildHint>>,
    cam: Query<&GlobalTransform, With<crate::player::PlayerCamera>>,
) {
    // С блоком в руке у двери или люка: ПКМ их откроет, ставить — с Shift.
    let door = aim.target.is_some() && cam.single().is_ok_and(super::doors::aimed);
    let want = if door { "Shift + ПКМ — поставить блок" } else { text(&aim, tool.started()) };
    let Ok((mut t, mut vis)) = q.single_mut() else {
        // Шрифты грузятся на старте, узел создаём, когда они есть.
        let Some(fonts) = fonts else { return };
        commands.spawn((
            BuildHint,
            Text::new(want),
            fonts.text(18.0),
            TextColor(Color::WHITE),
            TextShadow { offset: Vec2::splat(2.0), color: Color::srgba(0.0, 0.05, 0.15, 0.95) },
            TextLayout::justify(Justify::Center),
            Node {
                position_type: PositionType::Absolute,
                // Ниже подсказки «[E] …» (56 %), чтобы не налезали.
                top: Val::Percent(61.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                ..default()
            },
            if want.is_empty() { Visibility::Hidden } else { Visibility::Inherited },
            GlobalZIndex(5),
        ));
        return;
    };
    vis.set_if_neq(if want.is_empty() { Visibility::Hidden } else { Visibility::Inherited });
    if !want.is_empty() && t.0 != want {
        t.0 = want.to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::building::{blocks::Block, grid::Part, placement::Target, shapes};

    fn aim(block: Block, mark: bool) -> Aim {
        let part = Part { block, mask: shapes::FULL, orient: 1 };
        let mut a = Aim::default();
        a.target = Some(Target { cell: IVec3::ZERO, part, verdict: Ok(()), fill: 0.0 });
        a.mark = mark;
        a
    }

    #[test]
    fn hint_matches_the_block_in_hand() {
        assert_eq!(text(&Aim::default(), false), "");
        assert_eq!(text(&aim(Block::Stone, false), false), "");
        assert_eq!(text(&aim(Block::StoneSlab, false), false), "");
        assert_eq!(text(&aim(Block::BrickStairs, false), false), "V — повернуть");
        assert_eq!(text(&aim(Block::PalmLog, false), false), "V — повернуть");
        assert_eq!(text(&aim(Block::Door, false), false), "V — повернуть");
        assert_eq!(text(&aim(Block::Glass, true), false), "ПКМ — первая точка");
        assert_eq!(text(&aim(Block::Curved, false), true), "V — другой угол · ЛКМ — отмена");
    }
}
