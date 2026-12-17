use super::{on_entity, set_visible};
use crate::conversation::cutscene::sounds::stop_clip;
use crate::conversation::cutscene::{
    ANIMATE_FACE, Acting, CHANGE_VISIBILITY, CutHidden, CutsceneSound, Playing, Released, SPEAK_LINE, has_action,
};
use crate::vector::ToGlam;
use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;
use paragon_core::conversation::cutscene::cutscene_player::EndPlace;
use paragon_core::conversation::participants::{Participants, Released as LetGo, let_go};

/// A cutscene let go: its figures gone, its creatures put back (a script's where they were bound; a
/// line's at their final places on the stage, flattened, but one a script moved since binding where
/// the script put it) and given back their own update.
///
/// The teardown (0x007E10A0, at 0x007E1396-0x007E1511; DAOLib dev/CUTSCENES.md, 172313c): a line cut's
/// creature (put back 0) whose place and facing both equal the bind record's (0x004D4EB0, exact float
/// equality) goes to the stage's FinalPos; any other is set at its own place (SetPosition 0x00695540
/// with its current place), so it stays where a script put it: arl100pt_meet_at_mill's UT_LocalJump of
/// Teagan to the mill, in his conversation's last action, is kept (#218).
pub(in super::super) fn release(
    queue: &mut CommandQueue,
    mut playing: Playing,
    world: &mut paragon_core::world::World,
    mut participants: Option<&mut Participants>,
    release_from_scene: Option<&mut dyn FnMut(&mut paragon_core::world::World, u32, Option<i32>)>,
) {
    // Restore every link before any temporary parent can recursively despawn a mapped drawing.
    playing.unlink(&mut Commands::new(queue, world.ecs()), |_| false);
    // Each sound action's destructor (0x007D91A0): stopped where the player's +0x1B4 byte is set (0x007D9209), else
    // pinned to play out.
    let stop = playing.shows_continue();
    queue.push(move |w: &mut World| {
        if let Some(mut sounds) = w.get_resource_mut::<bevy::ecs::message::Messages<CutsceneSound>>() {
            sounds.write(CutsceneSound::Release { stop });
        }
    });
    // Each ChangeVisibility action's destructor (0x007DBAE0) runs `Reset` (0x007D44D0): `Actor::SetVisible` with what
    // `paragon_core::conversation::cutscene::actions::action_change_visibility_reset` answers for the actor's object,
    // its effects run or taken off inside the call with the tables of the machine installed in the rules' world.
    for i in 0..playing.actors.len() {
        if has_action(&playing.cut.actors[i], CHANGE_VISIBILITY) {
            let active = paragon_core::conversation::cutscene::actions::action_change_visibility_reset(
                world,
                playing.actors[i].object,
            );
            world.with_installed_tables(|f| {
                set_visible(f, &playing.cut.actors, i, &mut playing.actors[i], active);
            });
        }
    }
    // `Actor::Reset` (0x007D8920) runs each action's Reset, a movie's (0x007CE920) its Stop (0x007CE880), started or
    // not: the OnMovie ducking stopped once for each movie action, with those of a Stop the host had not yet taken; the
    // player is closed with its cut (video.rs `play`).
    playing.stop_movies();
    for stop in playing.movie_stops.drain(..) {
        world.tell(stop);
    }
    // `CutscenePlayer::Teardown` (0x007E10A0) calls `Actor::Reset` (0x007D8920) on every actor first; its look-at part
    // is the look-at's own system's (`ActorReset`), told whether the cut's conversation lists the actor
    // (`FindConversationParticipant` 0x007CD250).
    for acted in &playing.actors {
        if let Some(entity) = acted.entity.filter(|_| !acted.figure) {
            // `Reset` removes each clip the actor put on the model (`RemoveAnimation` 0x007CE290 for each clip record,
            // and for the three pose clips while its +0x450 is set), as each animation action's destructor does
            // (0x007D95C0): every clip of the cut stopped through the creature's animation set ([`stop_clip`]).
            for (&node, name) in &acted.stop_names {
                queue.push(stop_clip(entity, name, node));
            }
            let participant = acted
                .object
                .is_some_and(|o| participants.as_deref().is_some_and(|p| p.ids().contains(&o)));
            // `Reset`'s tail, `ResetModelAnimation` (0x007CE600): a mapped actor's creature's model (its animation
            // set's, `AnimBase::ForwardAnimatable9C` 0x00A5D2B0) has its `headBase` node and all under it put at rest
            // (the object's slot +0x9C, `Object::ResetHeadBaseNodeToRest` 0x00543410), before the actions' destructors
            // stop its face below. An unmapped actor's own model takes the same (0x007CE62C) and is destroyed with the
            // actor: its figure is despawned below.
            on_entity(queue, entity, move |mut e| {
                e.insert(crate::creature::lookat::ActorReset { participant });
                crate::creature::face::reset_head_base_node_to_rest(&mut e);
            });
        }
    }
    // Each actor's own end: a figure of the cut's gone, a face action's or a spoken line's destructor
    // (~ActionAnimateFace 0x007D98D0, ~ActionSpeakLine 0x007D9760; core's `action_speak_line_destructor`): the actor's
    // face player stopped, whatever face it plays, which eases its last pose out, a voice's face its voice stopped
    // unless the cut was played through; its fade then ended where the player's +0x1B4 byte is set. A script cut's
    // spoken line's own voice is freed where +0x1B4 is set (a skip to the end), else left to play out; a line cut's is
    // the conversation's slot, which the line change has stopped already (below).
    //
    // The exe tears a line's cut down inside the next line's `ShowLine`, before that line's voice begins. Here a line's
    // cut is let go the frame after the conversation moved on (`follow_dialogue` runs before the dialogue's update), by
    // when the line change has stopped the old line's voice and its face (dialogue.rs `voice_line`: its Hush or Speak)
    // and a conversation's face on the creature is the next line's, which the destructor never met: it is left alone.
    let speak_line_stop = paragon_core::conversation::cutscene::actions::action_speak_line_destructor(
        playing.player.played_through(),
        playing.shows_continue(),
    );
    if speak_line_stop.stop_voice
        && playing.line.is_none()
        && playing.cut.actors.iter().any(|a| has_action(a, SPEAK_LINE))
    {
        queue.push(|w: &mut World| {
            w.write_message(crate::audio::Hush(crate::audio::VoiceSlot::Cutscene));
        });
    }
    for (actor, acted) in playing.cut.actors.iter().zip(&playing.actors) {
        let Some(entity) = acted.entity else { continue };
        if acted.figure {
            on_entity(queue, entity, |e| e.despawn());
            continue;
        }
        if actor
            .actions
            .iter()
            .any(|x| matches!(x.kind.number(), ANIMATE_FACE | SPEAK_LINE))
        {
            let stop = speak_line_stop.face;
            let line = playing.line.is_some();
            on_entity(queue, entity, move |mut e| {
                let next_lines = line
                    && e.get::<crate::creature::face::FacePlay>()
                        .is_some_and(crate::creature::face::FacePlay::is_conversation_voice);
                if !next_lines {
                    crate::creature::face::stop_animation(&mut e, stop.rest, stop.stop_voice, stop.cancel_fade);
                }
            });
        }
        on_entity(queue, entity, |mut e| {
            super::bind::give_back_trees(&mut e);
            e.remove::<Acting>()
                .remove::<CutHidden>()
                .remove::<crate::render::lights::HeldSubset>()
                .remove::<crate::render::lights::HeldRoom>()
                .insert(Released);
        });
    }
    // Then each bound object in the order bound (`CutscenePlayer::~CutscenePlayer` 0x007E10A0 over +0xEC): its
    // automatic showing back (+0x23D set, 0x007E1336), placed where the player says (core's
    // `CutscenePlayer::end_place`), and given back (`UnbindObject` 0x007CF3D0) before the next is placed. A line's cut
    // only marks its creatures for removal from the conversation's participants, which release them when the next
    // line's cut has bound its own (`bind`, 0x007E4196), a line with no cut comes, or the conversation ends
    // (dialogue.rs `finish`); a script's cut lets each go (`ReleaseObjectFromScene` 0x007F2800, `release_from_scene`:
    // its look built again from what it has equipped, CREATURE_SPAWN_DEAD read again, event 1026), so a script hearing
    // one's release sees the earlier ones placed.
    let mut release_from_scene = release_from_scene;
    for record in playing.player.binds() {
        let Some(acted) = playing.actors.iter().find(|a| a.object == Some(record.object)) else {
            continue;
        };
        if let Some(m) = world.model_state_mut(record.object) {
            m.shown_automatic = true;
        }
        // Its place and facing set by core's rule (`CutscenePlayer::place_at_end`: SetPosition 0x00695540 with its own
        // snap, only a creature sent to its stage end place moved far enough to snap), the drawing put where the world
        // has it.
        let place = world.with_installed_tables(|f| playing.player.place_at_end(f.world, f.tables, record));
        let landed = world.place(record.object).map(|o| (o.position.glam(), o.facing()));
        let back = match (place, landed, acted.bound_at) {
            (Some(EndPlace::Bound), Some((p, _)), Some(b)) => Some(b.with_translation(p)),
            (Some(_), Some((p, facing)), Some(b)) => Some(
                b.with_translation(p)
                    .with_rotation(Quat::from_rotation_z(facing.to_radians())),
            ),
            _ => None,
        };
        if let (Some(entity), Some(back)) = (acted.entity, back) {
            on_entity(queue, entity, move |mut e| {
                e.insert(back);
            });
            // Kept by the world as a script's place is, so the drawn one follows.
            world.mark_placed(record.object);
        }
        // Set at its stage end place, a creature's areas of effect go with it (`CCCreature::ReattachAreasOfEffect`
        // 0x006B3070, CALL at 0x007E14FC).
        if matches!(place, Some(EndPlace::Stage { .. })) {
            paragon_core::game::combat::aoe::carry_attached(
                &mut paragon_core::scripting::delivery::functions(world).game,
                record.object,
            );
        }
        if playing.line.is_some() {
            if let Some(participants) = participants.as_deref_mut() {
                participants.mark(record.object);
            }
        } else {
            let_go(
                world,
                &LetGo {
                    id: record.object,
                    froze: playing.froze.contains(&record.object),
                    ambient: -1,
                },
            );
            if let Some(release) = release_from_scene.as_deref_mut() {
                release(world, record.object, acted.row_before);
            }
        }
    }
    if let Some(area) = paragon_core::game::party::selection::current_area(world) {
        // `CCArea::ResumeAfterCutscene` (0x0067CAD0, CALL at 0x007E1784).
        paragon_core::world::creature::room_visibility::resume_after_cutscene(world, area);
    }
    debug!("cutscene {} let go at {:.2} s", playing.name, playing.player.time());
}
