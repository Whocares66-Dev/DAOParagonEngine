//! Cycling the explore mode's target with the messages `SelectNext/PreviousCreatureTargetMessage`,
//! `...HostileTargetMessage` and `...UsableObjectMessage` (`GameModeExplore::HandleMessage_*` 0x0070EE10 .. 0x0070F580):
//! (`SelectNextCreatureTargetMessage` 0x0070EE10, `SelectPreviousCreatureTargetMessage` 0x0070EE90, `SelectNextHostileTargetMessage`
//! 0x0070F400, `SelectPreviousHostileTargetMessage` 0x0070F480, `SelectNextUsableObjectMessage` 0x0070F500,
//! `SelectPreviousUsableObjectMessage` 0x0070F580), the core's candidate rules and sorted step (`paragon_core::step_sorted_target`, 0x007C52C0), with the host's answers
//! (screen x, distance, the primary action's kind) built here from the camera and the script world.
//!
//! The rule each handler's iterator asks of an object is `AreaObjectsIterator::IsCandidate` (0x007C4C90, a call through the
//! iterator's function slot), here the closure the handler passes.
//!
//! Each handler is `StepSortedTarget` over the objects its rule accepts, from `g_selectedTarget` (0x00C06794), then
//! `GameModeExplore::SelectTarget` (0x0070D030) with the id it gives. Here that is [`SelectedTarget`], whose change gives the
//! controlled creature's look-at its slot 2 (`SetLookAtTarget(id, 2)` 0x0070D147, creature/lookat.rs `controlled_look`), and which aim.rs's
//! reading of `g_selectedTarget` is to take (it takes it as none until it does).
//!
//! No key sends these messages: neither keymap.gda nor `RegisterActions` binds one of the six (Tab is `HighlightObjects`),
//! so they come from whatever writes a [`KeyMessage`] (the remote control, the interface's messages, a pad's binding).
//!
//! INFERRED (#169): a placeable's primary action kind (0x0070CAD0) taken as use (8) when it is active and interactive,
//! as glow.rs takes its glow; a creature's from [`creature_kind`]; the object's slot 0x6C ("selectable now") taken as
//! active and interactive; +0x23C as not hidden; the object's position taken as its origin. Not ported of
//! `SelectTarget`: the "targeted" console line, the hover object (glow.rs sets it from the cursor), and the byte +0x6EC kept while
//! input 0x46 or 0x3D is down. `GetTargetingStartObjectId` (0x0070C7D0, [`paragon_core::targeting_start`]) is the
//! pad's targeting mode's, not these handlers'.

use crate::input::KeyMessage;
use crate::input::controls::creature_kind;
use crate::render::render_path::PathCamera;
use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::prelude::*;
use paragon_core::{Candidate, TargetRule, step_sorted_target};

/// `g_selectedTarget` (0x00C06794): the object the target-cycling messages last selected.
#[derive(Resource, Default, Debug, PartialEq, Eq)]
pub struct SelectedTarget(pub Option<u32>);

/// The rule and the step a message text asks for.
fn request(text: &str) -> Option<(TargetRule, i32)> {
    Some(match text {
        "SelectNextCreatureTargetMessage" => (TargetRule::Creature, 1),
        "SelectPreviousCreatureTargetMessage" => (TargetRule::Creature, -1),
        "SelectNextHostileTargetMessage" => (TargetRule::Hostile, 1),
        "SelectPreviousHostileTargetMessage" => (TargetRule::Hostile, -1),
        "SelectNextUsableObjectMessage" => (TargetRule::Usable, 1),
        "SelectPreviousUsableObjectMessage" => (TargetRule::Usable, -1),
        _ => return None,
    })
}

/// A selected target gone from the world is dropped, as the engine's object id would stop resolving.
/// The candidates are collected as `StepSortedTarget` does through its iterator's collector (the call at 0x007C5308, `AreaObjectsIterator::CollectCandidates` 0x007C5430).
#[allow(clippy::too_many_arguments)]
pub fn cycle(
    mut messages: MessageReader<KeyMessage>,
    cameras: Query<(&Camera, &GlobalTransform), With<PathCamera>>,
    objects: Query<(&ScriptObject, &GlobalTransform, &Visibility)>,
    world: Res<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut selected: ResMut<SelectedTarget>,
) {
    let asks: Vec<(TargetRule, i32)> = messages
        .read()
        .filter_map(|m| match m {
            KeyMessage::Other(text) => request(text),
            _ => None,
        })
        .collect();
    if asks.is_empty() {
        return;
    }
    let Some((camera, eye)) = cameras.iter().find(|(c, _)| c.is_active) else {
        return;
    };
    let w = &world.0;
    if selected.0.is_some_and(|id| w.get(id).is_none()) {
        selected.0 = None;
    }
    // `AreaObjectsIterator::CollectCandidates` (0x007C5430): only the controlled creature's area's objects.
    let in_area = paragon_core::collect_candidates(w);
    let mut candidates: Vec<Candidate> = Vec::new();
    for (object, at, visibility) in &objects {
        let id = object.0;
        if !in_area.contains(&id) || candidates.iter().any(|c| c.id == id) {
            continue;
        }
        let Some(o) = w.get(id) else { continue };
        let is_creature = o.kind == paragon_core::ObjectType::Creature;
        if !is_creature && o.kind != paragon_core::ObjectType::Placeable {
            continue;
        }
        let interactive = crate::render::glow::interactive(o);
        let has_primary_action = if is_creature {
            let dialog = paragon_core::conversation::conversation_resref(w, id).is_some();
            creature_kind(w, &install.0, id, dialog) != 0
        } else {
            interactive
        };
        let position = at.translation();
        let viewport = camera.world_to_viewport(eye, position).ok();
        let size = camera.logical_viewport_size();
        let on_screen =
            matches!((viewport, size), (Some(p), Some(s)) if p.x >= 0.0 && p.y >= 0.0 && p.x < s.x && p.y < s.y);
        candidates.push(Candidate {
            id,
            screen_x: viewport.map_or(0, |p| p.x as i32),
            is_creature,
            has_primary_action,
            flag_23c: *visibility != Visibility::Hidden,
            selectable: interactive,
            distance_to_camera: eye.translation().distance(position),
            on_screen,
        });
    }
    for (rule, step) in asks {
        if let Some(id) = step_sorted_target(&candidates, rule, selected.0, step) {
            selected.0 = Some(id);
        }
    }
}

/// The explore mode's action messages on a target, and the pad's target modes: `PerformSecondaryActionOnTargetUnderCursorMessage` (0x00713300, Shift and
/// the act button's release) on the object under the cursor, and `PerformDefaultActionOnTargetMessage` (0x00713350) and
/// `PerformSecondaryActionOnTargetMessage` (0x00713390) on the target the cycling messages selected ([`SelectedTarget`]): the
/// object's primary or secondary kind, carried out as a click does (core `interface/explore_actions.rs`). An object gone does
/// nothing.
pub fn perform_actions(
    mut messages: MessageReader<KeyMessage>,
    under: Res<crate::input::controls::UnderCursor>,
    mut selected: ResMut<SelectedTarget>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
) {
    for m in messages.read() {
        let (target, secondary) = match m {
            // The pad's targeting modes begin from `GetTargetingStartObjectId` (0x0070C7D0): `ActivateLinearTargetModeMessage`
            // (0x0070D650, which first zeroes the stick's +0xB4 and +0xB8, a pad's: not kept) and
            // `ActivateAnalogTargetModeMessage` (0x0070D680) select that object. No pad target is pending here.
            KeyMessage::Other("ActivateLinearTargetModeMessage" | "ActivateAnalogTargetModeMessage") => {
                let exists = |id: &u32| world.0.get(*id).is_some();
                let controlled = Some(paragon_core::controlled(&world.0)).filter(exists);
                selected.0 = paragon_core::get_targeting_start_object_id(None, selected.0.filter(exists), controlled);
                continue;
            }
            KeyMessage::PerformSecondaryActionUnderCursor => match *under {
                crate::input::controls::UnderCursor::Object(id) => (id, true),
                _ => continue,
            },
            KeyMessage::Other("PerformDefaultActionOnTargetMessage") => match selected.0 {
                Some(id) => (id, false),
                None => continue,
            },
            KeyMessage::Other("PerformSecondaryActionOnTargetMessage") => match selected.0 {
                Some(id) => (id, true),
                None => continue,
            },
            _ => continue,
        };
        if world.0.get(target).is_none() {
            continue;
        }
        let talkers = paragon_core::conversation::with_conversation(&world.0);
        let host = crate::input::controls::ClickHost::new(&install.0, talkers);
        crate::input::controls::order_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
            if secondary {
                paragon_core::perform_secondary_action(f, &host, target);
            } else {
                paragon_core::perform_primary_action(f, &host, target);
            }
        });
        info!(
            "{} action on {}",
            if secondary { "secondary" } else { "primary" },
            world.0.get(target).map_or("?", |o| o.tag.as_str())
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The six messages map to a rule and a direction; others are not these handlers'.
    #[test]
    fn the_messages_name_a_rule_and_a_direction() {
        assert_eq!(
            request("SelectNextHostileTargetMessage"),
            Some((TargetRule::Hostile, 1))
        );
        assert_eq!(
            request("SelectPreviousUsableObjectMessage"),
            Some((TargetRule::Usable, -1))
        );
        assert_eq!(
            request("SelectPreviousCreatureTargetMessage"),
            Some((TargetRule::Creature, -1))
        );
        assert_eq!(request("SelectNextCharacterMessage"), None);
    }
}
