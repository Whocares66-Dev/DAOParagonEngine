//! Head part visibility for decapitation (`CAppearance::UpdateHeadPartVisibility` 0x006A6B90).

use crate::creature::figure::HasFigure;
use crate::creature::model_lod::{ModelLods, NodeHidden};
use crate::scripting::Draws;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;

/// The commands and queries that set a figure's nodes' semantic visibility ([`NodeHidden`] + `Visibility`) on the
/// figure's descendants.
#[derive(SystemParam)]
pub struct FigureNodes<'w, 's> {
    commands: Commands<'w, 's>,
    children: Query<'w, 's, &'static Children>,
    names: Query<'w, 's, &'static Name>,
    visibility: Query<'w, 's, (&'static mut Visibility, Option<&'static mut NodeHidden>)>,
}

/// Sets the semantic [`NodeHidden`] flag (`IRenderableNode::flags` bit `0x400`) and updates `Visibility` alongside
/// [`ModelLods::shows`] on every descendant of `figure` matching `name` case-insensitively (across all pre-spawned
/// LODs). Returns whether any matching node was found.
pub(super) fn set_node_hidden(
    nodes: &mut FigureNodes<'_, '_>,
    figure: Entity,
    lods: Option<&ModelLods>,
    name: &str,
    hidden: bool,
) -> bool {
    let mut found = false;
    for node in nodes.children.iter_descendants(figure) {
        if !nodes.names.get(node).is_ok_and(|n| n.eq_ignore_ascii_case(name)) {
            continue;
        }
        found = true;
        if let Ok((mut v, node_hidden)) = nodes.visibility.get_mut(node) {
            if let Some(mut node_hidden) = node_hidden {
                node_hidden.set_if_neq(NodeHidden(hidden));
            } else {
                nodes.commands.entity(node).insert(NodeHidden(hidden));
            }
            let drawn = !hidden && lods.is_none_or(|l| l.shows(node));
            let want = if drawn {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            v.set_if_neq(want);
        }
    }
    found
}

/// A creature drawn with its decapitated byte already set (a saved one) has its head parts hidden as its figure is
/// built: `SetupHeadParts` calls `UpdateHeadPartVisibility` (0x006A6B90) after `ApplyModelScale` for the model kinds s,
/// w, h and p (the CALL at 0x006C0424).
pub(super) fn hide_heads_of_the_decapitated(
    creatures: Query<&CreatureData>,
    fresh: Query<(&Draws, &HasFigure), Added<HasFigure>>,
    figures: Query<&ModelLods>,
    mut nodes: FigureNodes,
) {
    for (draws, figure) in &fresh {
        if creatures.get(draws.0).is_ok_and(|o| o.decapitated) {
            let figure = figure.entity();
            super::update_head_part_visibility(&mut nodes, figure, true, figures.get(figure).ok());
        }
    }
}
