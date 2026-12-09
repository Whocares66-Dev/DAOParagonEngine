//! Head part visibility for decapitation (`CAppearance::UpdateHeadPartVisibility` 0x006A6B90).

use crate::creature::figure::HasFigure;
use crate::creature::model_lod::ModelLods;
use crate::scripting::Draws;
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;

/// The model's node lookup `UpdateHeadPartVisibility` (0x006A6B90) is handed: the figure's node of that name, in any
/// letter case, is given the hidden flag (its `Visibility`, apart from the level of detail's, [`ModelLods::shows`]);
/// whether the figure has the node.
pub(super) fn set_head_node(
    figure: Entity,
    lods: Option<&ModelLods>,
    children: &Query<&Children>,
    names: &Query<&Name>,
    visibility: &mut Query<&mut Visibility>,
    name: &str,
    hidden: bool,
) -> bool {
    let Some(node) = children
        .iter_descendants(figure)
        .find(|&n| names.get(n).is_ok_and(|n| n.eq_ignore_ascii_case(name)))
    else {
        return false;
    };
    if let Ok(mut v) = visibility.get_mut(node) {
        let drawn = !hidden && lods.is_none_or(|l| l.shows(node));
        let want = if drawn {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *v != want {
            *v = want;
        }
    }
    true
}

/// A creature drawn with its decapitated byte already set (a saved one) has its head parts hidden as its figure is
/// built: `SetupHeadParts` calls `UpdateHeadPartVisibility` (0x006A6B90) after `ApplyModelScale` for the model kinds s,
/// w, h and p (the CALL at 0x006C0424).
pub(super) fn hide_heads_of_the_decapitated(
    creatures: Query<&CreatureData>,
    fresh: Query<(&Draws, &HasFigure), Added<HasFigure>>,
    figures: Query<&ModelLods>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut visibility: Query<&mut Visibility>,
) {
    for (draws, figure) in &fresh {
        if creatures.get(draws.0).is_ok_and(|o| o.decapitated) {
            let figure = figure.entity();
            super::update_head_part_visibility(
                figure,
                true,
                figures.get(figure).ok(),
                &children,
                &names,
                &mut visibility,
            );
        }
    }
}
