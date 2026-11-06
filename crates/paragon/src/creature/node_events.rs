//! A clip's events that hide and show a node of the creature's model (#353).
//!
//! `CCCreature::OnHideShowNodeEvent` (0x006A05C0), run for the clip events 0x27 (hide) and 0x28 (show): the event's text
//! names a node of the creature's model; it is looked up in the model's node tree, and its renderable flag 0x400 ("hidden")
//! is set (0x27) or cleared (0x28); where the flag changed the node's Umbra occlusion properties are synced. A name the model
//! has no node of does nothing. The flag is its own bit, apart from the level of detail's: a node hidden by an event and
//! shown again is still hidden if its level of detail is not the one drawn ([`ModelLods::shows`]).
//!
//! Inferred, not read: the node tree's lookup (vtable slot 0x70) is taken to be case-insensitive, as the clips' own node
//! names are (anim.rs `target_of`).

use crate::creature::figure::HasFigure;
use crate::creature::model_lod::ModelLods;
use bevy::prelude::*;
use daolib_sys::ClipEvent;

/// The clip event ids (events.gda): hide a node, show a node.
pub const HIDE_NODE: u32 = 0x27;
pub const SHOW_NODE: u32 = 0x28;

/// A clip's event 0x27 or 0x28, reached: the node of `entity`'s figure it names is hidden or shown.
#[derive(Message, Clone, Debug)]
pub struct HideShowNode {
    pub entity: Entity,
    pub show: bool,
    pub node: String,
}

pub struct NodeEventsPlugin;

impl Plugin for NodeEventsPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<HideShowNode>().add_systems(Update, hide_show_nodes);
    }
}

/// A clip's events 0x27 and 0x28 put into the Bevy clip.
pub fn add_events(events: &[ClipEvent], clip: &mut AnimationClip) {
    for e in events.iter().filter(|e| e.id == HIDE_NODE || e.id == SHOW_NODE) {
        let (show, node) = (e.id == SHOW_NODE, e.text.trim().to_owned());
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, _weight| {
            commands.write_message(HideShowNode {
                entity,
                show,
                node: node.clone(),
            });
        });
    }
}

fn hide_show_nodes(
    mut events: MessageReader<HideShowNode>,
    creatures: Query<&HasFigure>,
    figures: Query<&ModelLods>,
    children: Query<&Children>,
    names: Query<&Name>,
    mut visibility: Query<&mut Visibility>,
) {
    for event in events.read() {
        let Ok(figure) = creatures.get(event.entity).map(HasFigure::entity) else {
            continue;
        };
        let Some(node) = children
            .iter_descendants(figure)
            .find(|&n| names.get(n).is_ok_and(|n| n.eq_ignore_ascii_case(&event.node)))
        else {
            continue;
        };
        let Ok(mut shown) = visibility.get_mut(node) else {
            continue;
        };
        let drawn = event.show && figures.get(figure).map_or(true, |lods| lods.shows(node));
        *shown = if drawn {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A node an event hides is not drawn until another event shows it (0x006A05C0); a name the model lacks does nothing.
    #[test]
    fn an_event_hides_a_named_node_and_another_shows_it() {
        let mut app = App::new();
        app.add_plugins(NodeEventsPlugin);
        let creature = app.world_mut().spawn_empty().id();
        let figure = app
            .world_mut()
            .spawn((crate::creature::figure::FigureOf(creature), ChildOf(creature)))
            .id();
        let node = app
            .world_mut()
            .spawn((Name::new("Hood"), Visibility::Inherited, ChildOf(figure)))
            .id();
        let send = |app: &mut App, show: bool, node: &str| {
            app.world_mut().write_message(HideShowNode {
                entity: creature,
                show,
                node: node.into(),
            });
            app.update();
        };
        send(&mut app, false, "hood");
        assert_eq!(app.world().get::<Visibility>(node), Some(&Visibility::Hidden));
        send(&mut app, true, "nothing");
        assert_eq!(app.world().get::<Visibility>(node), Some(&Visibility::Hidden));
        send(&mut app, true, "HOOD");
        assert_eq!(app.world().get::<Visibility>(node), Some(&Visibility::Inherited));
    }
}
