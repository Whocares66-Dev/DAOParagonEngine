//! Applying the body writes collected during clip-event hand-out to Bevy entities.

use crate::creature::clipset::ClipSet;
use crate::creature::figure::HasFigure;
use crate::creature::model_lod::ModelLods;
use crate::movement::transition::MovementAnimEvent;
use crate::scripting::performer::Performer;
use crate::scripting::{ObjectDrawings, ScriptTrace};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::clip_end::{BlendStart, blend_start};
use paragon_core::animation::clip_events::ClipEvent;

use super::dispatch::Asked;
use super::head::set_head_node;

pub(super) fn write_body(In(asked): In<Vec<Asked>>, mut of: Bodies) {
    let mut writes = BodyWrites { of: &mut of };
    for asked in asked {
        writes.make(asked);
    }
}

/// The creatures' bodies as the hand-out's writes reach them: each object's drawing, their figures' nodes, their
/// performers, the messages the walk's readers take, and the script trace.
#[derive(SystemParam)]
pub(super) struct Bodies<'w, 's> {
    drawings: ObjectDrawings<'w, 's>,
    figures: Query<'w, 's, &'static HasFigure>,
    lods: Query<'w, 's, &'static ModelLods>,
    children: Query<'w, 's, &'static Children>,
    names: Query<'w, 's, &'static Name>,
    visibility: Query<'w, 's, &'static mut Visibility>,
    performers: Query<'w, 's, &'static Performer>,
    sets: Query<'w, 's, &'static mut ClipSet>,
    rows: crate::creature::clipset::Rows<'w, 's>,
    movement: MessageWriter<'w, MovementAnimEvent>,
    trace: Option<ResMut<'w, ScriptTrace>>,
}

/// The hand-out's asks made on the frame's entities, each object's found by its id ([`ObjectDrawings`]: an object the
/// hand-out destroyed still has its drawing through the frame).
pub(super) struct BodyWrites<'a, 'w, 's> {
    of: &'a mut Bodies<'w, 's>,
}

/// The figure of an object's entity, with its levels of detail where it has them.
fn figure_of<'q>(
    drawings: &ObjectDrawings,
    figures: &Query<&HasFigure>,
    lods: &'q Query<&ModelLods>,
    object: u32,
) -> Option<(Entity, Option<&'q ModelLods>)> {
    let figure = figures.get(drawings.entity(object)?).ok()?.entity();
    Some((figure, lods.get(figure).ok()))
}

impl BodyWrites<'_, '_, '_> {
    fn make(&mut self, asked: Asked) {
        match asked {
            Asked::ShowNode { object, node, shown } => self.show_node(object, &node, shown),
            Asked::HeadNode { object, node, hidden } => self.set_head_node(object, &node, hidden),
            Asked::Movement(event) => self.movement_animation_hears(event),
            Asked::BlendStart { object, clip } => self.blend_start(object, &clip),
            Asked::Say(line) => self.say(line),
        }
    }

    /// The node of the creature's figure of that name, in any letter case, is hidden or shown
    /// (`CCCreature::OnHideShowNodeEvent` 0x006A05C0: the renderable flag 0x400 set or cleared). The flag is its own
    /// bit, apart from the level of detail's: a node shown again is still not drawn if its level of detail is not the
    /// one drawn ([`ModelLods::shows`]).
    fn show_node(&mut self, object: u32, node: &str, shown: bool) {
        let Bodies {
            drawings,
            figures,
            lods,
            children,
            names,
            visibility,
            ..
        } = &mut *self.of;
        let Some((figure, lods)) = figure_of(drawings, figures, lods, object) else {
            return;
        };
        let Some(found) = children
            .iter_descendants(figure)
            .find(|&n| names.get(n).is_ok_and(|n| n.eq_ignore_ascii_case(node)))
        else {
            return;
        };
        let Ok(mut visibility) = visibility.get_mut(found) else {
            return;
        };
        let drawn = shown && lods.is_none_or(|l| l.shows(found));
        let want = if drawn {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != want {
            *visibility = want;
        }
    }

    fn set_head_node(&mut self, object: u32, node: &str, hidden: bool) {
        let Bodies {
            drawings,
            figures,
            lods,
            children,
            names,
            visibility,
            ..
        } = &mut *self.of;
        let Some((figure, lods)) = figure_of(drawings, figures, lods, object) else {
            return;
        };
        set_head_node(figure, lods, children, names, visibility, node, hidden);
    }

    /// An event the creature's movement animation hears, written as the message the walk's reader takes
    /// (movement/walk/start_stop.rs `hear_anim_events`, which runs after this): `MovementAnimController::OnAnimEvent`
    /// 0x00A6BFA0 picks its own kinds out of it.
    fn movement_animation_hears(&mut self, event: ClipEvent) {
        if let Some(entity) = self.of.drawings.entity(event.owner) {
            self.of.movement.write(MovementAnimEvent { entity, event });
        }
    }

    /// A tracked overlay fades while the main animation keeps playing. A normal clip hands on
    /// at this mark only if it still owns the main slot.
    fn blend_start(&mut self, object: u32, clip: &str) {
        let Some(entity) = self.of.drawings.entity(object) else {
            return;
        };
        let Ok(performer) = self.of.performers.get(entity) else {
            return;
        };
        let Some(&(node, _)) = performer.clips.file_clip(clip) else {
            return;
        };
        let Ok(mut set) = self.of.sets.get_mut(entity) else {
            return;
        };
        match blend_start(performer.kinds.of(node)) {
            BlendStart::Fade => {
                if set.overlays().iter().any(|&(n, _)| n == node) {
                    set.fade_overlay(node);
                }
            }
            BlendStart::Done => {
                if set.main() == Some(node)
                    && let Some(rows) = self.of.rows.of(entity)
                    && rows.current() != crate::creature::clipset::MOVEMENT_ANIMATION
                {
                    set.end_at_blend_start(node, rows);
                }
            }
        }
    }

    fn say(&mut self, line: String) {
        debug!("{line}");
        if let Some(trace) = self.of.trace.as_deref_mut() {
            trace.push(line);
        }
    }
}
