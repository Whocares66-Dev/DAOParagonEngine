//! The cutscene's actors bound to the area's creatures and released, and the area held and let go on.

use crate::conversation::cutscene::playing::quat;
use crate::conversation::cutscene::sounds::stop_clip;
use crate::conversation::cutscene::stage::apply_henchman_actions;
use crate::conversation::cutscene::{
    ANIMATE_FACE, Acted, Acting, CHANGE_VISIBILITY, CutHidden, CutsceneSound, Figure, Playing, Released, SPEAK_LINE,
};
use crate::scripting::Draws;
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::ecs::entity::RemoteAllocator;
use bevy::ecs::system::SystemParam;
use bevy::ecs::world::CommandQueue;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::conversation::cutscene as rules;
use paragon_core::conversation::cutscene::cutscene_player::{BindRecord, CutscenePlayer, EndPlace};
use paragon_core::conversation::cutscene::step;
use paragon_core::conversation::participants::{
    Participants, Released as LetGo, bind_object, erase, let_go, release_effects,
};
use paragon_formats::cutscene::Actor;

/// `write` made on `entity` as `queue` is applied, passed by where the entity is gone, as `Commands`' `try_` and
/// silenced writes are: a bind's and a release's writes to the app are queued beside the rules they interleave with,
/// which hold the whole world while they run (plan-b2c section 4: a host's commands by an owned queue applied after the
/// call).
pub(crate) fn on_entity(queue: &mut CommandQueue, entity: Entity, write: impl FnOnce(EntityWorldMut) + Send + 'static) {
    queue.push(move |world: &mut World| {
        if let Ok(e) = world.get_entity_mut(entity) {
            write(e);
        }
    });
}

/// The drawings a bind may take: each object's entity and its place as drawn ([`Drawings::places`]).
#[derive(SystemParam)]
pub(crate) struct Drawings<'w, 's> {
    creatures: Query<'w, 's, (Entity, &'static Draws, &'static Transform)>,
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
    objects: crate::scripting::ObjectDrawings<'w, 's>,
}

impl Drawings<'_, '_> {
    /// Each object's entity with its place, by the object's id: the drawing its id finds, where it is
    /// placed. Read before a bind, which runs over the whole world (core's, which holds the app's): the bind reads the
    /// places as they stood when it began, its own writes to the app queued to after it.
    pub(crate) fn places(&self) -> HashMap<u32, (Entity, Transform)> {
        self.creatures
            .iter()
            .filter_map(|(entity, draws, at)| {
                let id = self.ids.get(draws.0).ok()?.0;
                (self.objects.entity(id) == Some(entity)).then_some((id, (entity, *at)))
            })
            .collect()
    }
}

/// Binds a cut's actors: a mapped one to the area's creature (made active and shown, the module told, its commands
/// cleared, held from its update), any other that moves or plays to a figure of its own. Each mapped actor's bind is
/// `CutscenePlayer::BindObject`'s (its call of `BindLookAt` at 0x007CF3B8). An actor LoadCutscene's pairs gave an
/// object (`Playing::paired`) is bound to it; `owner` is the cut's `OWNER` entry, a line's cut's alone. `drawn` is each
/// object's drawing and place ([`Drawings::places`]); what the bind writes to the app goes to `queue`, its figures'
/// entities from `ids`.
pub(super) fn bind(
    queue: &mut CommandQueue,
    ids: &RemoteAllocator,
    playing: &mut Playing,
    world: &mut paragon_core::world::World,
    scripts: &mut dyn paragon_core::conversation::Scripts,
    owner: &[(String, u32)],
    drawn: &HashMap<u32, (Entity, Transform)>,
    mut participants: Option<&mut Participants>,
) {
    // In the list's order as state 1 binds (0x007E3E20, after the moves at 0x007E3DD8): a `HENCHMAN` actor takes the party's
    // next member in that order. An actor LoadCutscene mapped is not resolved (`Actor::Bind` 0x007E36B0 resolves only while
    // its +0x1C0 is -1).
    for &i in &playing.bind_order {
        let actor = &playing.cut.actors[i];
        let acted = &mut playing.actors[i];
        let mut pair = playing.paired.get(i).copied().unwrap_or_default();
        // An actor LoadCutscene mapped nothing resolves its mapping tag, and what it finds goes through `BindObjectToActor`
        // (CALL 0x007E3847): a creature or a placeable is bound, any other object leaves the null model.
        if pair.object().is_none()
            && let Some(found) = rules::player::bound_object(world, &actor.mapping_tag, owner, &mut playing.henchmen)
        {
            rules::player::bind_object_to_actor(world, found, &mut pair);
        }
        let object = pair.object();
        if let Some(object) = object
            && let Some((entity, at)) = drawn.get(&object)
        {
            let entity = *entity;
            let mut henchman_bound = false;
            acted.entity = Some(entity);
            acted.object = Some(object);
            acted.bound_at = Some(*at);
            // The bind record takes the object's facing as the creature update before it left it (BindObjectToActor 0x007E30B0,
            // +0x130): a turn the owner began at the conversation's entry is kept to the release.
            if let Some(o) = world.place_mut(object) {
                o.set_facing(at.rotation.to_euler(EulerRot::ZYX).0.to_degrees());
            }
            record_bind(&mut playing.player, actor, object, world);
            // The mapped creature (+0x1C0), which alone has a model holder (`GetEntity` 0x007CF410) and a look: a placeable's
            // actor has its model only (+0x154).
            let mapped = pair.creature == Some(object);
            // What this actor keeps on of the look it was bound in (Actor::Bind, at 0x007E3C29, for a mapped creature:
            // 0x007E3BD4..0x007E3BF8; CreatureData::cut_worn).
            if mapped && let Some(c) = world.creature_mut(object) {
                c.cut_worn = Some(i32::from(actor.inventory));
            }
            if let Some(o) = world.get(object) {
                // BindObjectToActor (0x007E30B0, the caller of ApplyHenchmanActions): core's rule.
                if rules::player::bind_object_to_actor_takes_henchman(
                    playing.henchman,
                    &playing.cut.henchman_tag,
                    o.kind,
                    &o.tag,
                ) {
                    playing.henchman = Some(i);
                    henchman_bound = true;
                }
            }
            // `ForceModelLevel` (CALL 0x007CD160 at 0x007E39C6) on the model `GetEntity` gives (0x007CF410: a mapped creature's),
            // before BindObject (at 0x007E3A00), whose `SaveLodState` therefore keeps the forced levels: the release puts them
            // back, so the creature keeps the cut's levels after it (#467). `GetEntity` answers none for a placeable's actor
            // (the `JZ` at 0x007E39C1).
            if mapped && let Some(m) = world.model_state_mut(object) {
                m.force_model_level(actor.lod);
            }
            // BindObject (0x007CF390): through the conversation's participants for a line's cut, which bind a creature the
            // first time only (BindParticipant 0x007F1E90); BindLookAt (0x007F2460) direct for a script's. A participant is
            // frozen while it is listed (participants.rs), so only a script's cut's actor is given its update back at its
            // release.
            // A participant's barks it ends go to `World::bark_clears`, taken by dialogue.rs in the same frame.
            let script_cut = participants.is_none();
            if bind_object(world, scripts, participants.as_deref_mut(), object) && script_cut {
                playing.froze.push(object);
            }
            // Whether its model is in the scene as bound: `Actor::SetVisible` tests the scene's list itself (its CALL at 0x007D4358,
            // 0x007D4363), so a creature still out of it is so here too. Read after the bind, whose `BindLookAt` shows it
            // (0x007F24C5); a participant bound again is not shown again.
            acted.out_of_scene = !world.model_state(object).is_some_and(|o| o.scene.listed());
            // The end of Actor::Bind (UpdatePoseTransition 0x007CE490, called at 0x007E3CF4, once per actor): the creature's
            // record takes the actor's ambient pattern for the release to restore (0x007F0790, the store at 0x007CE4DA), and the
            // pose before, the loop's offset and the transition come of its pose and loop time
            // ([`paragon_core::conversation::cutscene::follower_ani_hack::PoseTimer::update_pose_transition`]). Whether `ApplyFollowerAniHack` strips the actor is known once its tree
            // is ([`prepare`]), which makes the transition again from the record as found here.
            if !acted.pose_bound {
                acted.pose_bound = true;
                let record = participants.as_deref_mut().and_then(|p| {
                    p.set_ambient(object, actor.ambient_anim);
                    p.pose_record(object)
                });
                acted.record_found = record.as_deref().copied();
                acted.state.pose.update_pose_transition(record);
            }
            on_entity(queue, entity, |mut e| {
                e.insert(Acting);
            });
            // The model's scale (its slot 0xAC at 0x007E3B5F), where the actor's is not 1: core's rule.
            if let Some(scale) = rules::player::bind_model_scale(actor.scale) {
                let scaled = at.with_scale(Vec3::splat(scale));
                on_entity(queue, entity, move |mut e| {
                    e.insert(scaled);
                });
            }
            if henchman_bound {
                apply_henchman_actions(&mut playing.cut, i);
                playing.plain = None;
            }
            continue;
        }
        // An actor with no creature of the area's ends its bind the same way, with no participant record.
        if !acted.pose_bound {
            acted.pose_bound = true;
            acted.state.pose.update_pose_transition(None);
        }
        // `Actor::Bind` (0x007E36B0, daodecomp CutscenePlayer.cpp:1220-1306) makes the model of any actor that names one, or
        // the figure of its template, and adds it to the scene, tracks or not: one placed by a JumpToPlace alone, or standing
        // at its origin, is drawn. The null model draws nothing.
        let null = actor.model.eq_ignore_ascii_case("tools_null");
        // An effect's model (fxm_, fxa_: the mercury, a transition's glow) is the effects' to draw
        // (#28), not a figure's.
        let effect = actor.model.to_ascii_lowercase().starts_with("fx");
        // A pair that made the model the null one (`BindObjectToActor` 0x007E32F8) leaves nothing to draw: `Actor::Bind`
        // makes the model its name gives before it looks at the template (0x007E3862 on, core's rule).
        let Some(own) = rules::player::bind_own_model(&actor.model, &actor.creature) else {
            continue;
        };
        if actor.master || effect || pair.null_model || null {
            continue;
        }
        let template = match own {
            // A name works with or without its extension: as given, then with `.mmh` (Actor::Bind 0x007E38EF through
            // CreateModelNode 0x005275C0, `.mmh` at 0x00AF6C70); the figure's files are named by adding it.
            rules::player::OwnModel::Model => actor.model.trim_end_matches(".mmh").to_owned(),
            rules::player::OwnModel::Figure => actor.creature.trim_end_matches(".utc").to_owned(),
        };
        // Drawn where its origin puts it until its tracks say otherwise.
        let (stage_at, stage_turn) = playing.player.stage();
        let at = stage_at.glam() + stage_turn.glam() * Vec3::from_array(actor.origin_position);
        let turn = stage_turn.glam() * quat(actor.origin_orientation);
        let entity = ids.alloc();
        let figure = (
            Name::new(format!("cutscene figure {}", actor.name)),
            Figure {
                template,
                at,
                turn,
                drawn: false,
                inventory: actor.inventory,
                // `ForceModelLevel` (0x007CD160 at 0x007E39C6) on the model `GetEntity` gives: the template's figure,
                // not a bare model.
                level: (own == rules::player::OwnModel::Figure)
                    .then(|| paragon_core::rendering::model_node::force_model_level(actor.lod)),
                scale: rules::player::bind_model_scale(actor.scale),
            },
            Acting,
        );
        queue.push(move |world: &mut World| {
            if let Err(e) = world.spawn_at(entity, figure) {
                warn!("cutscene figure: {e}");
            }
        });
        acted.entity = Some(entity);
        acted.figure = true;
    }
    // Each actor's bind ends by telling each of its actions it is bound (`Actor::Bind`'s loop at 0x007E3A35, the action's
    // slot +0x20): a JumpToPlace that starts at or before 0 puts its actor at its place at once (core's
    // `step::action_jump_to_place_on_bind`, 0x007CD3C0). The place rests on the stage, its file and the ground alone, and
    // the henchman's actions are applied before its own actions are told, so all the actors are told after the pass.
    let random = std::cell::Cell::new(*world.random());
    playing.with_step_ctx(&random, |ctx, _, actors| {
        for (a, acted) in actors.iter_mut().enumerate() {
            for n in 0..ctx.actors[a].actions.len() {
                step::action_jump_to_place_on_bind(ctx, a, n, &mut acted.state);
            }
        }
    });
    *world.random_mut() = random.get();
    // A line's cut, its actors bound, removes its conversation's marked participants (`CutscenePlayer::Update` state 1, CALL
    // `RemoveMarkedParticipants` 0x007F12E0 at 0x007E4196 where +0x23C is set): the previous cut's actors this one did not bind
    // again, and those `MakeLineCutscene` released, are let go and leave the list, so are no longer frozen.
    if let Some(participants) = participants {
        let (released, erased) = participants.remove_marked();
        release_effects(world, scripts, &released);
        erase(world, &erased);
    }
    suspend_area(world, playing);
    info!(
        "cutscene {}: {} actors bound to the area's creatures, {} figures",
        playing.name,
        playing.actors.iter().filter(|a| a.object.is_some()).count(),
        playing.actors.iter().filter(|a| a.figure).count()
    );
}

/// The bind record of an actor's world object (`BindObjectToActor` 0x007E30B0): the object's place and facing as the world
/// holds them now, the actor's `FinalPos` and `FinalOri`, and whether the end puts it back (`Actor::Bind` 0x007E36B0).
pub(super) fn record_bind(player: &mut CutscenePlayer, actor: &Actor, object: u32, world: &paragon_core::world::World) {
    let Some(o) = world.place(object) else { return };
    let leader = paragon_core::game::party::membership::leader(world.party_state());
    let record = BindRecord {
        object,
        position: o.position,
        facing: o.facing(),
        final_position: Vec3::from_array(actor.final_position).core(),
        final_orientation: quat(actor.final_orientation).core(),
        put_back: player.puts_back(leader, object),
    };
    player.bind(record);
}

/// `EC::Cutscene::Actor::SetVisible` (0x007D4220) for what of it reaches the creature's effects: an actor whose model is a
/// crust parent (another actor's crust parent id, +0x508, is its id; the first branch, 0x007D4262 on) only has the model's own
/// show or hide flag changed (slot 0xA4 asked at 0x007D42DC, then 0x9C or 0xA0 and 0x130, and the call ends): no scene
/// membership, no effects. One with no model (holder slot 0x60 null) is only added to or taken from the scene's list
/// (`ISceneInstance::AddObject` 0x0053A260, which appends it to the scene's list, CALL at 0x007D43EF; `RemoveObject`, CALL at 0x007D4401) with no effects run (0x007D43A1): `acted.entity`, the model, is that test here. The flag is `CutHidden` and the figure's visibility (`update`), so here it does nothing. Any other, with its model put into the scene or taken out of it (the model's membership of the scene's list not as
/// asked, [`Acted::out_of_scene`]) and a creature mapped (not a placeable) with a model in the area, has the creature's effects run (`visible`,
/// CALL at 0x007D43BA) or taken off (CALL at 0x007D43D6) through `CCCreature::SetEffectsActive` (0x006A0F10,
/// [`paragon_core::game::effects::suspend::set_effects_active`]), inside the call over `game`, whose tables an apply reads.
/// The model's own show and hide is `CutHidden` and the figure's visibility (`update`).
pub(super) fn set_visible(
    game: &mut paragon_core::game::Game<'_>,
    actors: &[Actor],
    i: usize,
    acted: &mut Acted,
    visible: bool,
) {
    let id = actors[i].id;
    let is_crust_parent = actors.iter().any(|a| a.crust_target == Some(id));
    let (Some(object), Some(_model)) = (acted.object, acted.entity) else {
        return;
    };
    if is_crust_parent || acted.out_of_scene == !visible {
        return;
    }
    acted.out_of_scene = !visible;
    // Only the mapped creature's (`GetMappedCreature` 0x007CDD10, its id kept for a creature alone): a placeable's actor has
    // its model added to or taken from the scene and no effects run (daodecomp Cutscene.cpp:4185-4220).
    if game
        .world
        .get(object)
        .is_some_and(|o| o.kind == paragon_core::world::state::object::ObjectType::Creature)
    {
        paragon_core::game::effects::suspend::set_effects_active(game, object, visible);
    }
}

/// A cutscene let go: its figures gone, its creatures put back (a script's where they were bound; a
/// line's at their final places on the stage, flattened, but one a script moved since binding where
/// the script put it) and given back their own update.
///
/// The teardown (0x007E10A0, at 0x007E1396-0x007E1511; DAOLib dev/CUTSCENES.md, 172313c): a line cut's
/// creature (put back 0) whose place and facing both equal the bind record's (0x004D4EB0, exact float
/// equality) goes to the stage's FinalPos; any other is set at its own place (SetPosition 0x00695540
/// with its current place), so it stays where a script put it: arl100pt_meet_at_mill's UT_LocalJump of
/// Teagan to the mill, in his conversation's last action, is kept (#218).
pub(super) fn release(
    queue: &mut CommandQueue,
    mut playing: Playing,
    world: &mut paragon_core::world::World,
    mut participants: Option<&mut Participants>,
    release_from_scene: Option<&mut dyn FnMut(&mut paragon_core::world::World, u32, Option<i32>)>,
) {
    // Each sound action's destructor (0x007D91A0): stopped where the player's +0x1B4 byte is set (0x007D9209), else
    // pinned to play out.
    let stop = playing.shows_continue();
    queue.push(move |w: &mut World| {
        if let Some(mut sounds) = w.get_resource_mut::<bevy::ecs::message::Messages<CutsceneSound>>() {
            sounds.write(CutsceneSound::Release { stop });
        }
    });
    // Each ChangeVisibility action's destructor (0x007DBAE0) runs `Reset` (0x007D44D0): `Actor::SetVisible` with what
    // `paragon_core::conversation::cutscene::actions::action_change_visibility_reset` answers for the actor's object, its
    // effects run or taken off inside the call with the tables of the machine installed in the rules' world.
    for i in 0..playing.actors.len() {
        if playing.cut.actors[i]
            .actions
            .iter()
            .any(|x| x.kind.number() == CHANGE_VISIBILITY)
        {
            let active = paragon_core::conversation::cutscene::actions::action_change_visibility_reset(
                world,
                playing.actors[i].object,
            );
            world.with_installed_tables(|f| {
                set_visible(&mut f.game, &playing.cut.actors, i, &mut playing.actors[i], active)
            });
        }
    }
    // `Actor::Reset` (0x007D8920) runs each action's Reset, a movie's (0x007CE920) its Stop (0x007CE880), started or not: the
    // OnMovie ducking stopped once for each movie action, with those of a Stop the host had not yet taken; the player is
    // closed with its cut (video.rs `play`).
    playing.stop_movies();
    for stop in playing.movie_stops.drain(..) {
        world.tell(stop);
    }
    // `CutscenePlayer::Teardown` (0x007E10A0) calls `Actor::Reset` (0x007D8920) on every actor first; its look-at part is the look-at's own
    // system's (`ActorReset`), told whether the cut's conversation lists the actor (`FindConversationParticipant` 0x007CD250).
    for acted in &playing.actors {
        if let Some(entity) = acted.entity.filter(|_| !acted.figure) {
            // `Reset` removes each clip the actor put on the model (`RemoveAnimation` 0x007CE290 for each clip record, and for
            // the three pose clips while its +0x450 is set), as each animation action's destructor does (0x007D95C0): every clip
            // of the cut stopped
            // through the creature's animation set ([`stop_clip`]).
            for (&node, name) in &acted.stop_names {
                queue.push(stop_clip(entity, name, node));
            }
            let participant = acted
                .object
                .is_some_and(|o| participants.as_deref().is_some_and(|p| p.ids().contains(&o)));
            on_entity(queue, entity, move |mut e| {
                e.insert(crate::creature::lookat::ActorReset { participant });
            });
            // `Reset`'s tail, `ResetModelAnimation` (0x007CE600): a mapped actor's creature's model (its animation set's,
            // `AnimBase::ForwardAnimatable9C` 0x00A5D2B0) has its `headBase` node and all under it put at rest (the object's
            // slot +0x9C, `Object::ResetHeadBaseNodeToRest` 0x00543410), before the actions' destructors stop its face
            // below. An unmapped actor's own model takes the same (0x007CE62C) and is destroyed with the actor: its
            // figure is despawned below.
            on_entity(queue, entity, |mut e| {
                crate::creature::face::reset_head_base_node_to_rest(&mut e);
            });
        }
    }
    // Each actor's own end: a figure of the cut's gone, a face action's or a spoken line's destructor (~ActionAnimateFace
    // 0x007D98D0, ~ActionSpeakLine 0x007D9760; core's `action_speak_line_destructor`): the actor's face player stopped,
    // whatever face it plays, which eases its last pose out, a voice's face its voice stopped unless the cut was played
    // through; its fade then ended where the player's +0x1B4 byte is set. A script cut's spoken line's own voice is freed
    // where +0x1B4 is set (a skip to the end), else left to play out; a line cut's is the conversation's slot, which the
    // line change has stopped already (below).
    //
    // The exe tears a line's cut down inside the next line's `ShowLine`, before that line's voice begins. Here a line's
    // cut is let go the frame after the conversation moved on (`follow_dialogue` runs before the dialogue's update), by
    // when the line change has stopped the old line's voice and its face (dialogue.rs `voice_line`: its Hush or Speak)
    // and a conversation's face on the creature is the next line's, which the destructor never met: it is left alone.
    let speak_line_stop = paragon_core::conversation::cutscene::actions::action_speak_line_destructor(
        playing.player.played_through(),
        playing.shows_continue(),
    );
    let speaks = |actor: &Actor| actor.actions.iter().any(|x| x.kind.number() == SPEAK_LINE);
    if speak_line_stop.stop_voice && playing.line.is_none() && playing.cut.actors.iter().any(speaks) {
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
                        .is_some_and(|f| f.is_conversation_voice());
                if !next_lines {
                    crate::creature::face::stop_animation(&mut e, stop.rest, stop.stop_voice, stop.cancel_fade);
                }
            });
        }
        on_entity(queue, entity, |mut e| {
            e.remove::<Acting>()
                .remove::<CutHidden>()
                .remove::<crate::render::lights::HeldSubset>()
                .remove::<crate::render::lights::HeldRoom>()
                .insert(Released);
        });
    }
    // Then each bound object in the order bound (`CutscenePlayer::~CutscenePlayer` 0x007E10A0 over +0xEC): its automatic
    // showing back (+0x23D set, 0x007E1336), placed where the player says (core's `CutscenePlayer::end_place`), and given
    // back (`UnbindObject` 0x007CF3D0) before the next is placed. A line's cut only marks its creatures for removal from the
    // conversation's participants, which release them when the next line's cut has bound its own (`bind`, 0x007E4196), a line
    // with no cut comes, or the conversation ends (dialogue.rs `finish`); a script's cut lets each go
    // (`ReleaseObjectFromScene` 0x007F2800, `release_from_scene`: its look built again from what it has equipped,
    // CREATURE_SPAWN_DEAD read again, event 1026), so a script hearing one's release sees the earlier ones placed.
    let mut release_from_scene = release_from_scene;
    for record in playing.player.binds().to_vec() {
        let Some(acted) = playing.actors.iter().find(|a| a.object == Some(record.object)) else {
            continue;
        };
        if let Some(m) = world.model_state_mut(record.object) {
            m.shown_automatic = true;
        }
        // Its place and facing set by core's rule (`CutscenePlayer::place_at_end`: SetPosition 0x00695540 with its own snap,
        // only a creature sent to its stage end place moved far enough to snap), the drawing put where the world has it.
        let place =
            world.with_installed_tables(|f| playing.player.place_at_end(f.game.world, f.game.tables(), &record));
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
    info!("cutscene {} let go at {:.2} s", playing.name, playing.player.time());
}

/// `CutscenePlayer::Update` state 2 (0x007E3F4A-0x007E4017): with the flags byte +0x99's bit 1 set, as `Start` 0x007CD0D0 sets it,
/// the area suspended with `emit` 1 (0x007E3F76, `CCArea::SuspendForCutscene` 0x0067C980: [`paragon_core::world::creature::room_visibility::suspend_for_cutscene`];
/// its rooms are world/rooms.rs'), then, with bit 2 clear, every projectile cleared with no impact (`ClearProjectiles`
/// 0x00442940: [`paragon_core::game::combat::projectile_manager::clear_projectiles`]) and each object the player bound shown
/// (slot 0x134 with 1, 0x007E4089-0x007E409F). Bit 2 is zero from the constructor (`CutscenePlayer::CutscenePlayer` stores 0 at +0x99) and no method sets it (the setters read
/// are 0x007CD010 for bit 0 and `Start` for bit 1), so the branch is always this one. The area is the player's own (+0x0), which
/// `CutscenePlayer::Load` (0x007E1A00-0x007E1A5E) takes from `CCModule::CurrentArea` (0x005FE470, [`paragon_core::game::party::selection::current_area`])
/// when the cut is made; the same area stands when it starts.
fn suspend_area(world: &mut paragon_core::world::World, playing: &Playing) {
    if let Some(area) = paragon_core::game::party::selection::current_area(world) {
        paragon_core::world::creature::room_visibility::suspend_for_cutscene(world, area, true);
    }
    paragon_core::game::combat::projectile_manager::clear_projectiles(world);
    for object in playing.bound_objects() {
        paragon_core::world::creature::room_visibility::set_shown_in_room(world, object, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::cutscene::ANIMATION;
    use crate::conversation::cutscene::LineKey;
    use crate::conversation::cutscene::tests_support::{action_of, blank_actor, blank_cut};
    use crate::vector::ToCore;
    use paragon_core::conversation::cutscene::actor::DEFAULT_HEIGHT;
    use paragon_formats::cutscene::{Action, Cutscene};

    /// The teardown (0x007E10A0; DAOLib dev/CUTSCENES.md, 172313c): a line cut's creature whose own place and
    /// facing still equal those at binding goes to its FinalPos on the stage; one a script moved during the cut
    /// stays where the script put it (#218, Teagan's jump to the mill). A script cut's go back to their bind place
    /// either way (put back 1, 0x007E1381 to 0x007E1513).
    #[test]
    fn a_line_cut_leaves_a_creature_a_script_moved() {
        let release_with = |line: Option<LineKey>| {
            let mut ecs = World::new();
            let mut world = paragon_core::world::World::default();
            let area = world.add(
                paragon_core::world::state::object::ObjectType::Area,
                "area",
                "area",
                world.module(),
                Vec3::ZERO.core(),
            );
            let bound = Transform::from_xyz(1.0, 2.0, 0.0);
            let actor = Actor {
                final_position: [10.0, 0.0, 0.0],
                final_orientation: [0.0, 0.0, 0.0, 1.0],
                ..blank_actor()
            };
            let cut = Cutscene {
                actors: vec![actor.clone(), actor],
                ..blank_cut()
            };
            let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), line);
            let mut entities = Vec::new();
            for (i, tag) in ["teagan", "perth"].into_iter().enumerate() {
                let object = world.add(
                    paragon_core::world::state::object::ObjectType::Creature,
                    tag,
                    tag,
                    area,
                    Vec3::new(1.0, 2.0, 0.0).core(),
                );
                let entity = ecs.spawn(bound).id();
                let acted = &mut playing.actors[i];
                acted.entity = Some(entity);
                acted.object = Some(object);
                acted.bound_at = Some(bound);
                // Its track moved its drawing.
                acted.position = Some(Vec3::new(4.0, 4.0, 0.0)).core();
                record_bind(&mut playing.player, &playing.cut.actors[i], object, &world);
                entities.push((entity, object));
            }
            // A script's SetPosition on the first during the cut (UT_LocalJump).
            world.place_mut(entities[0].1).unwrap().position = Vec3::new(350.0, 332.0, 37.0).core();
            let mut queue = bevy::ecs::world::CommandQueue::default();
            release(&mut queue, playing, &mut world, None, None);
            queue.apply(&mut ecs);
            entities
                .iter()
                .map(|(e, o)| {
                    (
                        ecs.get::<Transform>(*e).unwrap().translation,
                        world.place(*o).unwrap().position,
                    )
                })
                .collect::<Vec<_>>()
        };
        let line = release_with(Some(("arl110cr_teagan".into(), 173)));
        assert_eq!(
            line[0],
            (Vec3::new(350.0, 332.0, 37.0), Vec3::new(350.0, 332.0, 37.0).core())
        );
        assert_eq!(line[1], (Vec3::new(10.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0).core()));
        let script = release_with(None);
        assert_eq!(script[0].0, Vec3::new(1.0, 2.0, 0.0));
        assert_eq!(script[1].0, Vec3::new(1.0, 2.0, 0.0));
    }

    /// Fixture: where each object of [`bound_cut`] stood when bound.
    const BOUND_AT: Vec3 = Vec3::new(1.0, 2.0, 0.0);
    /// Fixture: each actor's FinalPos in [`bound_cut`], on an identity stage.
    const FINAL_AT: Vec3 = Vec3::new(10.0, 0.0, 0.0);

    /// A cut whose actors are each bound to a new object of `kinds` in `area`, standing at [`BOUND_AT`] as bound, drawn
    /// there, its track having moved it, its FinalPos [`FINAL_AT`] on an identity stage.
    fn bound_cut(
        ecs: &mut World,
        world: &mut paragon_core::world::World,
        area: u32,
        kinds: &[paragon_core::world::state::object::ObjectType],
        line: Option<LineKey>,
    ) -> (Playing, Vec<(Entity, u32)>) {
        bound_cut_on(ecs, world, area, kinds, line, (Vec3::ZERO, Quat::IDENTITY))
    }

    /// [`bound_cut`] on a stage.
    fn bound_cut_on(
        ecs: &mut World,
        world: &mut paragon_core::world::World,
        area: u32,
        kinds: &[paragon_core::world::state::object::ObjectType],
        line: Option<LineKey>,
        stage: (Vec3, Quat),
    ) -> (Playing, Vec<(Entity, u32)>) {
        let actor = Actor {
            final_position: FINAL_AT.to_array(),
            final_orientation: [0.0, 0.0, 0.0, 1.0],
            ..blank_actor()
        };
        let cut = Cutscene {
            actors: vec![actor; kinds.len()],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, stage, line);
        let mut bound = Vec::new();
        for (i, &kind) in kinds.iter().enumerate() {
            let tag = format!("o{i}");
            let object = world.add(kind, &tag, &tag, area, BOUND_AT.core());
            let entity = ecs.spawn(Transform::from_translation(BOUND_AT)).id();
            let acted = &mut playing.actors[i];
            acted.entity = Some(entity);
            acted.object = Some(object);
            acted.bound_at = Some(Transform::from_translation(BOUND_AT));
            acted.position = Some(Vec3::new(4.0, 4.0, 0.0)).core();
            record_bind(&mut playing.player, &playing.cut.actors[i], object, world);
            bound.push((entity, object));
        }
        (playing, bound)
    }

    /// The objects whose throttle the rules stored the wake-up value in since the last look, in id order, every store taken
    /// ([`paragon_core::game::creature_throttle::ThrottleStore`]).
    fn woken(world: &mut paragon_core::world::World) -> Vec<u32> {
        use paragon_core::game::creature_throttle::ThrottleStore;
        world
            .ids()
            .into_iter()
            .filter(|&o| world.remove_part::<ThrottleStore>(o).is_some_and(|s| s.wake))
            .collect()
    }

    fn area_of(world: &mut paragon_core::world::World, tag: &str) -> u32 {
        let module = world.module();
        world.add(
            paragon_core::world::state::object::ObjectType::Area,
            tag,
            tag,
            module,
            Vec3::ZERO.core(),
        )
    }

    fn release_now(
        ecs: &mut World,
        playing: Playing,
        world: &mut paragon_core::world::World,
        participants: Option<&mut Participants>,
    ) {
        let mut queue = bevy::ecs::world::CommandQueue::default();
        release(&mut queue, playing, world, participants, None);
        queue.apply(ecs);
    }

    /// `CutscenePlayer::Teardown` (0x007E10A0): only a creature set at its stage end place is reattached
    /// (`CCCreature::ReattachAreasOfEffect` 0x006B3070, CALL at 0x007E14FC, in the branch from 0x007E1402), but every
    /// branch sets the place through `CCObject::SetPosition(p, true)` (0x00695540: at the stage end place, where a script
    /// left it, 0x007E1503, and where it was bound, 0x007E1513), whose `OnPositionChanged` (0x00697AE0, through the
    /// creature's 0x006B5EF0) moves its linked areas of effect to it first (`MoveLinkedObjects` 0x006969F0): in each case
    /// the area of effect stands where its owner is set.
    #[test]
    fn teardown_0x007e10a0_moves_linked_areas_of_effect_with_every_place_set() {
        /// Fixture: a living creature's health.
        const HEALTH: f32 = 10.0;
        const CURRENT: paragon_core::world::properties::PropertyValue =
            paragon_core::world::properties::PropertyValue::Current;
        let run = |line: Option<LineKey>, moved: bool| {
            let mut ecs = World::new();
            let mut world = paragon_core::world::World::default();
            let area = area_of(&mut world, "area");
            let (playing, bound) = bound_cut(
                &mut ecs,
                &mut world,
                area,
                &[paragon_core::world::state::object::ObjectType::Creature],
                line,
            );
            let creature = bound[0].1;
            world.store_property(creature, paragon_core::game::combat::HEALTH, CURRENT, HEALTH);
            let aoe = world.add(
                paragon_core::world::state::object::ObjectType::AreaOfEffect,
                "",
                "",
                area,
                Vec3::ZERO.core(),
            );
            world.insert_part(
                aoe,
                paragon_core::game::combat::aoe::AoeData {
                    shape: b'S',
                    radius: 3.0,
                    owner: creature,
                    ..Default::default()
                },
            );
            if moved {
                world.place_mut(creature).unwrap().position = Vec3::new(30.0, 0.0, 0.0).core();
            }
            release_now(&mut ecs, playing, &mut world, None);
            (
                world.place(creature).unwrap().position,
                world.place(aoe).unwrap().position,
            )
        };
        let line = || -> Option<LineKey> { Some(("c".into(), 1)) };
        assert_eq!(run(line(), false), (FINAL_AT.core(), FINAL_AT.core()), "stage place");
        assert_eq!(
            run(line(), true),
            (Vec3::new(30.0, 0.0, 0.0).core(), Vec3::new(30.0, 0.0, 0.0).core()),
            "moved by a script"
        );
        assert_eq!(run(None, false), (BOUND_AT.core(), BOUND_AT.core()), "put back");
    }

    /// 0x007E1381/0x007E138B: a placeable in a line's cut goes back to where it was bound (0x007E1513), not to its FinalPos as an
    /// unmoved creature does; an object neither creature nor placeable is passed by (0x007E1359), left where it is drawn.
    #[test]
    fn teardown_0x007e10a0_puts_a_placeable_back_and_passes_other_objects_by() {
        let mut ecs = World::new();
        let mut world = paragon_core::world::World::default();
        let area = area_of(&mut world, "area");
        let kinds = [
            paragon_core::world::state::object::ObjectType::Placeable,
            paragon_core::world::state::object::ObjectType::Creature,
            paragon_core::world::state::object::ObjectType::Waypoint,
        ];
        let (playing, bound) = bound_cut(&mut ecs, &mut world, area, &kinds, Some(("c".into(), 1)));
        let drawn = Vec3::new(5.0, 5.0, 0.0);
        ecs.entity_mut(bound[2].0).insert(Transform::from_translation(drawn));
        release_now(&mut ecs, playing, &mut world, None);
        let at = |i: usize| ecs.get::<Transform>(bound[i].0).unwrap().translation;
        assert_eq!(at(0), BOUND_AT, "placeable");
        assert_eq!(at(1), FINAL_AT, "creature");
        assert_eq!(at(2), drawn, "waypoint");
    }

    /// 0x007E1336: each bound object takes its automatic showing back (+0x23D = 1), wherever it stands, not only those of the
    /// area the teardown resumes.
    #[test]
    fn teardown_0x007e10a0_gives_each_bound_object_its_automatic_showing_back() {
        let mut ecs = World::new();
        let mut world = paragon_core::world::World::default();
        let area = area_of(&mut world, "area");
        let elsewhere = area_of(&mut world, "other");
        world.module_lists_mut().stage_area = Some(area);
        let (playing, bound) = bound_cut(
            &mut ecs,
            &mut world,
            elsewhere,
            &[paragon_core::world::state::object::ObjectType::Creature],
            None,
        );
        world.model_state_mut(bound[0].1).unwrap().shown_automatic = false;
        release_now(&mut ecs, playing, &mut world, None);
        assert!(world.model_state(bound[0].1).unwrap().shown_automatic);
    }

    /// 0x007E1784: after the bound objects the player's area is resumed (`CCArea::ResumeAfterCutscene` 0x0067CAD0): an object
    /// of it that the cut never bound is shown and takes its automatic showing back; another area's is not touched.
    #[test]
    fn teardown_0x007e10a0_resumes_the_current_area() {
        let mut ecs = World::new();
        let mut world = paragon_core::world::World::default();
        let area = area_of(&mut world, "area");
        let elsewhere = area_of(&mut world, "other");
        world.module_lists_mut().stage_area = Some(area);
        let here = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "here",
            "here",
            area,
            Vec3::ZERO.core(),
        );
        let away = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "away",
            "away",
            elsewhere,
            Vec3::ZERO.core(),
        );
        for o in [here, away] {
            let m = world.model_state_mut(o).unwrap();
            m.shown_in_room = false;
            m.shown_automatic = false;
        }
        woken(&mut world);
        let playing = Playing::new("t".into(), blank_cut(), (Vec3::ZERO, Quat::IDENTITY), None);
        release_now(&mut ecs, playing, &mut world, None);
        let x = world.model_state(here).unwrap();
        assert!(x.shown_in_room && x.shown_automatic);
        assert!(woken(&mut world).contains(&here));
        let y = world.model_state(away).unwrap();
        assert!(!y.shown_in_room && !y.shown_automatic);
    }

    /// 0x007E170B: each placed object is unbound (`UnbindObject` 0x007CF3D0); in a line's cut that marks its creature for
    /// removal from the conversation's participants, and leaves one the cut did not bind unmarked.
    #[test]
    fn teardown_0x007e10a0_unbinds_a_line_cuts_creatures() {
        let mut ecs = World::new();
        let mut world = paragon_core::world::World::default();
        let area = area_of(&mut world, "area");
        let (playing, bound) = bound_cut(
            &mut ecs,
            &mut world,
            area,
            &[
                paragon_core::world::state::object::ObjectType::Creature,
                paragon_core::world::state::object::ObjectType::Creature,
            ],
            Some(("c".into(), 1)),
        );
        let other = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "other",
            "other",
            area,
            Vec3::ZERO.core(),
        );
        let mut participants = Participants::default();
        for o in [bound[0].1, bound[1].1, other] {
            participants.add_participant(o);
        }
        release_now(&mut ecs, playing, &mut world, Some(&mut participants));
        assert_eq!(participants.remove_marked().1, vec![bound[0].1, bound[1].1]);
    }

    /// 0x007E1402: a creature not put back that still stands as bound goes to its stage end place whether or not a track of the
    /// cut ever placed its actor: the record's FinalPos (+0x1C) is read with no such test.
    #[test]
    fn teardown_0x007e10a0_sends_an_unmoved_creature_no_track_placed_to_its_stage_end_place() {
        let mut ecs = World::new();
        let mut world = paragon_core::world::World::default();
        let area = area_of(&mut world, "area");
        let (mut playing, bound) = bound_cut(
            &mut ecs,
            &mut world,
            area,
            &[paragon_core::world::state::object::ObjectType::Creature],
            Some(("c".into(), 1)),
        );
        playing.actors[0].position = None;
        release_now(&mut ecs, playing, &mut world, None);
        assert_eq!(ecs.get::<Transform>(bound[0].0).unwrap().translation, FINAL_AT);
        assert_eq!(world.place(bound[0].1).unwrap().position, FINAL_AT.core());
    }

    /// 0x007E142D..0x007E14CA: the stage end place is the stage's place plus FinalPos turned by the stage's orientation, and the
    /// creature faces the way the stage turns FinalOri's forward axis: on a stage a quarter turn about z, FinalPos (10, 0, 0)
    /// lies along the world's y and the facing is the quarter turn.
    #[test]
    fn teardown_0x007e10a0_places_a_creature_on_a_turned_stage() {
        let mut ecs = World::new();
        let mut world = paragon_core::world::World::default();
        let area = area_of(&mut world, "area");
        let stage_at = Vec3::new(100.0, 0.0, 0.0);
        let (playing, bound) = bound_cut_on(
            &mut ecs,
            &mut world,
            area,
            &[paragon_core::world::state::object::ObjectType::Creature],
            Some(("c".into(), 1)),
            (stage_at, Quat::from_rotation_z(90f32.to_radians())),
        );
        release_now(&mut ecs, playing, &mut world, None);
        let drawn = ecs.get::<Transform>(bound[0].0).unwrap();
        assert!(drawn.translation.distance(stage_at + Vec3::Y * FINAL_AT.x) < 1e-4);
        assert!((drawn.rotation * Vec3::Y).distance(Vec3::NEG_X) < 1e-4);
        assert!((world.place(bound[0].1).unwrap().facing() - 90.0).abs() < 1e-3);
    }

    /// 0x007E1124 and 0x007E11B1: every actor is reset (`Actor::Reset` 0x007D8920: a bound creature's look-at told, one that is
    /// no participant of a conversation here) and destroyed (`~Actor` 0x007E04E0: a figure of the cut's own is gone); the
    /// creature is no longer the cut's (the player's state 7, 0x007E10E3: `release` takes the cut whole).
    #[test]
    fn teardown_0x007e10a0_resets_each_actor_and_removes_the_cuts_own_figures() {
        let mut ecs = World::new();
        let mut world = paragon_core::world::World::default();
        let area = area_of(&mut world, "area");
        let (mut playing, bound) = bound_cut(
            &mut ecs,
            &mut world,
            area,
            &[
                paragon_core::world::state::object::ObjectType::Creature,
                paragon_core::world::state::object::ObjectType::Creature,
            ],
            None,
        );
        playing.actors[1].object = None;
        playing.actors[1].figure = true;
        ecs.entity_mut(bound[0].0).insert(Acting);
        release_now(&mut ecs, playing, &mut world, None);
        assert!(ecs.get_entity(bound[1].0).is_err(), "the figure");
        let creature = ecs.entity(bound[0].0);
        assert!(
            creature
                .get::<crate::creature::lookat::ActorReset>()
                .is_some_and(|r| !r.participant)
        );
        assert!(!creature.contains::<Acting>());
        assert!(creature.contains::<Released>());
    }

    /// `CutscenePlayer::Start` (0x007CD0D0) sets +0x99 bit 1, with which Update's state 2 suspends the current area
    /// (`CCArea::SuspendForCutscene` 0x0067C980 with emit 1, 0x007E3F76): an object of that area outside the party is shown,
    /// and filed for its throttle's wake; one of another area is not touched.
    #[test]
    fn start_suspends_the_current_area_showing_its_objects() {
        let mut world = paragon_core::world::World::default();
        let module = world.module();
        let area = world.add(
            paragon_core::world::state::object::ObjectType::Area,
            "area",
            "area",
            module,
            Vec3::ZERO.core(),
        );
        let elsewhere = world.add(
            paragon_core::world::state::object::ObjectType::Area,
            "other",
            "other",
            module,
            Vec3::ZERO.core(),
        );
        world.module_lists_mut().stage_area = Some(area);
        let here = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "here",
            "here",
            area,
            Vec3::ZERO.core(),
        );
        let away = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "away",
            "away",
            elsewhere,
            Vec3::ZERO.core(),
        );
        for o in [here, away] {
            world.model_state_mut(o).unwrap().shown_in_room = false;
        }
        woken(&mut world);
        let playing = Playing::new("t".into(), blank_cut(), (Vec3::ZERO, Quat::IDENTITY), None);
        suspend_area(&mut world, &playing);
        assert!(world.model_state(here).unwrap().shown_in_room);
        assert!(woken(&mut world).contains(&here));
        assert!(
            !world.model_state(away).unwrap().shown_in_room,
            "another area's object is not the suspend's"
        );
    }

    /// Once started, with +0x99 bit 2 clear, each object the player bound is shown in its room (slot 0x134 with 1,
    /// 0x007E4089-0x007E409F), wherever it stands, and filed for its throttle's wake; one already shown is not filed again.
    #[test]
    fn start_shows_each_object_the_player_bound() {
        let mut world = paragon_core::world::World::default();
        let module = world.module();
        let area = world.add(
            paragon_core::world::state::object::ObjectType::Area,
            "area",
            "area",
            module,
            Vec3::ZERO.core(),
        );
        let elsewhere = world.add(
            paragon_core::world::state::object::ObjectType::Area,
            "other",
            "other",
            module,
            Vec3::ZERO.core(),
        );
        world.module_lists_mut().stage_area = Some(area);
        let hidden = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "hidden",
            "hidden",
            elsewhere,
            Vec3::ZERO.core(),
        );
        let shown = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "shown",
            "shown",
            elsewhere,
            Vec3::ZERO.core(),
        );
        world.model_state_mut(hidden).unwrap().shown_in_room = false;
        world.model_state_mut(shown).unwrap().shown_in_room = true;
        woken(&mut world);
        let cut = Cutscene {
            actors: vec![blank_actor(), blank_actor()],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        playing.actors[0].object = Some(hidden);
        playing.actors[1].object = Some(shown);
        suspend_area(&mut world, &playing);
        assert!(world.model_state(hidden).unwrap().shown_in_room);
        assert!(world.model_state(shown).unwrap().shown_in_room);
        assert_eq!(woken(&mut world), vec![hidden]);
    }

    /// `Actor::Reset` (0x007D8920) at the teardown (0x007E10A0) on every actor, its look-at part told whether the cut's conversation lists the
    /// creature (`FindConversationParticipant` 0x007CD250); the model's held light subset (`SetModelPlace` 0x007CF450) goes with the cut.
    #[test]
    fn the_teardown_resets_each_actor_and_lets_its_light_subset_go() {
        /// Fixture: the subset a cut set.
        const HELD: i32 = 4;
        let mut ecs = World::new();
        let mut world = paragon_core::world::World::default();
        let area = world.add(
            paragon_core::world::state::object::ObjectType::Area,
            "area",
            "area",
            world.module(),
            Vec3::ZERO.core(),
        );
        let cut = Cutscene {
            actors: vec![blank_actor(), blank_actor()],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), Some(("c".into(), 1)));
        let mut participants = Participants::default();
        let mut entities = Vec::new();
        for (i, tag) in ["listed", "unlisted"].into_iter().enumerate() {
            let object = world.add(
                paragon_core::world::state::object::ObjectType::Creature,
                tag,
                tag,
                area,
                Vec3::ZERO.core(),
            );
            let entity = ecs
                .spawn((Transform::default(), crate::render::lights::HeldSubset(HELD), Acting))
                .id();
            playing.actors[i].entity = Some(entity);
            playing.actors[i].object = Some(object);
            if i == 0 {
                participants.add_participant(object);
            }
            entities.push(entity);
        }
        let mut queue = bevy::ecs::world::CommandQueue::default();
        release(&mut queue, playing, &mut world, Some(&mut participants), None);
        queue.apply(&mut ecs);
        let listed = ecs.get::<crate::creature::lookat::ActorReset>(entities[0]).unwrap();
        let unlisted = ecs.get::<crate::creature::lookat::ActorReset>(entities[1]).unwrap();
        assert!(listed.participant && !unlisted.participant);
        for e in entities {
            assert!(ecs.get::<crate::render::lights::HeldSubset>(e).is_none());
        }
    }

    /// `Actor::Reset` (0x007D8920) removes each clip the actor put on its model (`RemoveAnimation` 0x007CE290 for every clip
    /// record, the loop at 0x007D8940, and for the pose clips at 0x007D89FE on): at the teardown the cut's clips are
    /// stopped on a mapped creature, and a clip the cut did not put on plays on.
    #[test]
    fn actor_reset_0x007d8920_stops_each_clip_the_cut_put_on_the_model() {
        let (cuts, own) = (AnimationNodeIndex::new(1), AnimationNodeIndex::new(2));
        let mut ecs = World::new();
        let mut world = paragon_core::world::World::default();
        let cut = Cutscene {
            actors: vec![blank_actor()],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        let mut player = AnimationPlayer::default();
        player.start(cuts);
        player.start(own);
        let entity = ecs.spawn((Transform::default(), player, Acting)).id();
        playing.actors[0].entity = Some(entity);
        playing.actors[0].stop_names.insert(cuts, "clip".into());
        let mut queue = bevy::ecs::world::CommandQueue::default();
        release(&mut queue, playing, &mut world, None, None);
        queue.apply(&mut ecs);
        let player = ecs.get::<AnimationPlayer>(entity).unwrap();
        assert!(!player.is_playing_animation(cuts));
        assert!(player.is_playing_animation(own));
    }

    /// Fixture: a permanent visual effect, its visual made, listed on `holder`, so a suspension of its effects
    /// (`RemoveAllEffects` 0x007A1710) stops that visual at once.
    fn hold_made_visual(world: &mut paragon_core::world::World, holder: u32) {
        world
            .effects_mut(holder)
            .unwrap()
            .with_invalid_mut()
            .push(paragon_core::game::effects::EffectData {
                id: 1,
                kind: paragon_core::game::effects::TYPE_VISUAL_EFFECT,
                duration_type: paragon_core::game::effects::DURATION_TEMPORARY,
                visual: paragon_core::game::effects::Visual::Made,
                ..Default::default()
            });
    }

    /// The holders whose effects `Actor::SetVisible` took off since the last look, in order, taken: each suspension
    /// (`RemoveAllEffects` 0x007A1710) stops its holder's made visual at once.
    fn taken_off(world: &mut paragon_core::world::World) -> Vec<u32> {
        use paragon_core::game::effects::visuals::{Order, VisualOrder};
        world
            .take_told::<VisualOrder>()
            .into_iter()
            .filter_map(|told| match told {
                VisualOrder::Visual(Order::Stop {
                    holder,
                    immediate: true,
                    ..
                }) => Some(holder),
                _ => None,
            })
            .collect()
    }

    /// Whether `Actor::SetVisible` ran the creature's effects since the last look, the mark cleared: a resume
    /// (`ApplyAllEffects` 0x007A17D0) tells the creature its effects changed (slot 0x34, 0x007A16C5) whatever it lists.
    fn run(world: &mut paragon_core::world::World, creature: u32) -> bool {
        std::mem::replace(&mut world.creature_mut(creature).unwrap().timers.effects_dirty, false)
    }

    /// `Actor::SetVisible` over a game of `world` with no tables, as a test's app has none.
    fn set_visible_alone(
        world: &mut paragon_core::world::World,
        actors: &[Actor],
        i: usize,
        acted: &mut Acted,
        visible: bool,
    ) {
        set_visible(
            &mut paragon_core::scripting::delivery::functions(world).game,
            actors,
            i,
            acted,
            visible,
        );
    }

    /// `Actor::SetVisible` (0x007D4220): an actor another has as its crust parent only has its model's flag changed (the branch at
    /// 0x007D42DC), so a hide leaves its creature's effects running; any other actor's hide takes them off (CALL at 0x007D43D6)
    /// inside the call, and its show puts them back (0x007D43BA).
    #[test]
    fn set_visible_0x007d4220_a_crust_parent_keeps_its_effects() {
        /// Fixture: the ids of the two actors the test chooses.
        const PARENT: u32 = 1;
        /// Fixture: the actor that has `PARENT` as its crust parent.
        const CRUST: u32 = 2;
        use paragon_core::world::state::object::ObjectType;
        let actor = |id: u32, crust_target: Option<u32>| Actor {
            id,
            crust_target,
            ..blank_actor()
        };
        let hide = |actors: &[Actor]| {
            let mut world = paragon_core::world::World::default();
            let creature = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO.core());
            hold_made_visual(&mut world, creature);
            let mut acted = Acted {
                object: Some(creature),
                entity: Some(bevy::prelude::World::new().spawn_empty().id()),
                ..Default::default()
            };
            set_visible_alone(&mut world, actors, 0, &mut acted, false);
            (taken_off(&mut world), creature, acted.out_of_scene)
        };
        let (taken, _, out) = hide(&[actor(PARENT, None), actor(CRUST, Some(PARENT))]);
        assert!(taken.is_empty() && !out, "a crust parent's creature keeps its effects");
        let (taken, creature, out) = hide(&[actor(PARENT, None), actor(CRUST, None)]);
        assert_eq!(taken, [creature]);
        assert!(out);
    }

    /// Fixture for `Actor::SetVisible` (0x007D4220): a world with one creature holding a made visual, its effects' change mark
    /// cleared, and an actor's record mapped to it (when `mapped`) with a model (when `model`), out of the scene as `out`.
    fn visible_fixture(mapped: bool, model: bool, out: bool) -> (paragon_core::world::World, u32, Acted) {
        let mut world = paragon_core::world::World::default();
        let creature = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "c",
            "c",
            0,
            Vec3::ZERO.core(),
        );
        hold_made_visual(&mut world, creature);
        run(&mut world, creature);
        let acted = Acted {
            object: mapped.then_some(creature),
            entity: model.then(|| bevy::prelude::World::new().spawn_empty().id()),
            out_of_scene: out,
            ..Default::default()
        };
        (world, creature, acted)
    }

    /// Fixture: a cut's actors, the first with id 1, the second with id 2 and `crust_target`.
    fn visible_actors(crust_target: Option<u32>) -> Vec<Actor> {
        vec![
            Actor { id: 1, ..blank_actor() },
            Actor {
                id: 2,
                crust_target,
                ..blank_actor()
            },
        ]
    }

    /// `Actor::SetVisible` (0x007D4220): a crust parent's show takes the first branch too (0x007D42D1 to 0x007D4322): only
    /// its model's flag, so a creature out of the scene stays out and its effects are not run.
    #[test]
    fn set_visible_0x007d4220_a_crust_parents_show_runs_no_effects() {
        let (mut world, creature, mut acted) = visible_fixture(true, true, true);
        set_visible_alone(&mut world, &visible_actors(Some(1)), 0, &mut acted, true);
        assert!(!run(&mut world, creature) && taken_off(&mut world).is_empty());
        assert!(acted.out_of_scene, "the scene's list is not touched");
    }

    /// `Actor::SetVisible` (0x007D4220): a model already in the scene's list asked to show, or already out of it asked to
    /// hide, is left alone (the Contains test at 0x007D4358, the returns at 0x007D4368 and 0x007D4374).
    #[test]
    fn set_visible_0x007d4220_membership_as_asked_changes_nothing() {
        for (out, visible) in [(false, true), (true, false)] {
            let (mut world, creature, mut acted) = visible_fixture(true, true, out);
            set_visible_alone(&mut world, &visible_actors(None), 0, &mut acted, visible);
            assert!(
                !run(&mut world, creature) && taken_off(&mut world).is_empty(),
                "out {out}, visible {visible}"
            );
            assert_eq!(acted.out_of_scene, out);
        }
    }

    /// `Actor::SetVisible` (0x007D4220): a mapped creature's model in the scene, hidden, is taken out (slot 8 at 0x007D43CC)
    /// and the creature's effects are taken off inside the call (`SetEffectsActive(false)`, CALL at 0x007D43D6).
    #[test]
    fn set_visible_0x007d4220_a_hide_takes_the_creatures_effects_off() {
        let (mut world, creature, mut acted) = visible_fixture(true, true, false);
        set_visible_alone(&mut world, &visible_actors(None), 0, &mut acted, false);
        assert_eq!(taken_off(&mut world), [creature]);
        assert!(acted.out_of_scene);
    }

    /// `Actor::SetVisible` (0x007D4220): a mapped creature's model out of the scene, shown, is put back (slot 4 at 0x007D43B0)
    /// and the creature's effects are run inside the call (`SetEffectsActive(true)`, CALL at 0x007D43BA).
    #[test]
    fn set_visible_0x007d4220_a_show_runs_the_creatures_effects() {
        let (mut world, creature, mut acted) = visible_fixture(true, true, true);
        set_visible_alone(&mut world, &visible_actors(None), 0, &mut acted, true);
        assert!(run(&mut world, creature) && taken_off(&mut world).is_empty());
        assert!(!acted.out_of_scene);
    }

    /// `Actor::SetVisible` (0x007D4220): once hidden the model is out of the scene's list, so ChangeVisibility's next updates
    /// asking the same (0x007D44C0, every live update) take the effects off only once; a show then runs them once.
    #[test]
    fn set_visible_0x007d4220_a_repeated_ask_is_a_no_op() {
        let (mut world, creature, mut acted) = visible_fixture(true, true, false);
        let actors = visible_actors(None);
        for n in 0..3 {
            set_visible_alone(&mut world, &actors, 0, &mut acted, false);
            let once: &[u32] = if n == 0 { &[creature] } else { &[] };
            assert_eq!(taken_off(&mut world), once, "hide {n}");
            run(&mut world, creature);
        }
        for n in 0..3 {
            set_visible_alone(&mut world, &actors, 0, &mut acted, true);
            assert_eq!(run(&mut world, creature), n == 0, "show {n}");
        }
    }

    /// `Actor::SetVisible` (0x007D4220) through `CCCreature::SetEffectsActive` (0x006A0F10): the hide takes off the effects
    /// of the creature's equipped items too, after the creature's own.
    #[test]
    fn set_visible_0x007d4220_a_hide_reaches_the_equipped_items() {
        let (mut world, creature, mut acted) = visible_fixture(true, true, false);
        let item = world.add(
            paragon_core::world::state::object::ObjectType::Item,
            "i",
            "i",
            0,
            Vec3::ZERO.core(),
        );
        hold_made_visual(&mut world, item);
        world.holdings_mut(creature).unwrap().equipped.insert(3, item);
        set_visible_alone(&mut world, &visible_actors(None), 0, &mut acted, false);
        assert_eq!(taken_off(&mut world), [creature, item]);
    }

    /// `Actor::SetVisible` (0x007D4220): an actor with no creature mapped (`GetMappedCreature` null, 0x007D4385) only has its
    /// model added to or taken from the scene (0x007D43EF, 0x007D4401): no effects either way.
    #[test]
    fn set_visible_0x007d4220_no_creature_runs_no_effects() {
        for visible in [false, true] {
            let (mut world, creature, mut acted) = visible_fixture(false, true, visible);
            set_visible_alone(&mut world, &visible_actors(None), 0, &mut acted, visible);
            assert!(
                !run(&mut world, creature) && taken_off(&mut world).is_empty(),
                "visible {visible}"
            );
        }
    }

    /// `Actor::SetVisible` (0x007D4220): a placeable's actor has no mapped creature (`GetMappedCreature` 0x007CDD10 answers
    /// one for a creature alone): its model leaves the scene and comes back with the placeable's own effects untouched.
    #[test]
    fn set_visible_0x007d4220_a_placeables_actor_runs_no_effects() {
        let mut world = paragon_core::world::World::default();
        let placeable = world.add(
            paragon_core::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            0,
            Vec3::ZERO.core(),
        );
        hold_made_visual(&mut world, placeable);
        let mut acted = Acted {
            object: Some(placeable),
            entity: Some(bevy::prelude::World::new().spawn_empty().id()),
            ..Default::default()
        };
        set_visible_alone(&mut world, &visible_actors(None), 0, &mut acted, false);
        assert!(acted.out_of_scene, "its model taken from the scene");
        assert!(taken_off(&mut world).is_empty(), "no effects taken off");
        set_visible_alone(&mut world, &visible_actors(None), 0, &mut acted, true);
        assert!(!acted.out_of_scene, "its model back in the scene");
        assert!(
            world
                .take_told::<paragon_core::game::effects::visuals::VisualOrder>()
                .is_empty(),
            "none run"
        );
    }

    /// `Actor::SetVisible` (0x007D4220): an actor with no model (`GetModelHandle` null, the leave at 0x007D4234) does nothing.
    #[test]
    fn set_visible_0x007d4220_no_model_does_nothing() {
        for visible in [false, true] {
            let (mut world, creature, mut acted) = visible_fixture(true, false, visible);
            set_visible_alone(&mut world, &visible_actors(None), 0, &mut acted, visible);
            assert!(
                !run(&mut world, creature) && taken_off(&mut world).is_empty(),
                "visible {visible}"
            );
            assert_eq!(acted.out_of_scene, visible);
        }
    }

    /// What a cut's release did to an object's effects through `ActionChangeVisibility::Reset` (0x007D44D0): taken off
    /// (`SetEffectsActive(false)`), run (`SetEffectsActive(true)`), or neither.
    #[derive(Debug, PartialEq)]
    enum ResetEffects {
        TakenOff,
        Run,
        Untouched,
    }

    /// Fixture for `ActionChangeVisibility::Reset` (0x007D44D0), run by each ChangeVisibility action's destructor
    /// (0x007DBAE0) as the cut is let go: one actor with `changes` ChangeVisibility actions, mapped to an object of
    /// `kind` whose activity `set` shapes, holding a made visual, its model in the scene or out of it as `out`. Answers
    /// what the release did to that object's effects.
    fn reset_visibility(
        kind: paragon_core::world::state::object::ObjectType,
        set: impl FnOnce(&mut paragon_core::world::state::activity::Activity),
        out: bool,
        changes: usize,
    ) -> ResetEffects {
        let mut ecs = World::new();
        let mut world = paragon_core::world::World::default();
        let area = world.add(
            paragon_core::world::state::object::ObjectType::Area,
            "area",
            "area",
            world.module(),
            Vec3::ZERO.core(),
        );
        let object = world.add(kind, "c", "c", area, Vec3::ZERO.core());
        set(world.activity_mut(object).unwrap());
        hold_made_visual(&mut world, object);
        let creature = kind == paragon_core::world::state::object::ObjectType::Creature;
        if creature {
            run(&mut world, object);
        }
        let change = action_of(CHANGE_VISIBILITY);
        let cut = Cutscene {
            actors: vec![Actor {
                id: 1,
                actions: vec![change; changes],
                ..blank_actor()
            }],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), Some(("c".into(), 1)));
        playing.actors[0].entity = Some(ecs.spawn(Transform::default()).id());
        playing.actors[0].object = Some(object);
        playing.actors[0].out_of_scene = out;
        taken_off(&mut world);
        let mut queue = bevy::ecs::world::CommandQueue::default();
        release(&mut queue, playing, &mut world, None, None);
        queue.apply(&mut ecs);
        let taken: Vec<u32> = taken_off(&mut world).into_iter().filter(|&o| o == object).collect();
        match (taken.len(), creature && run(&mut world, object)) {
            (1, _) => ResetEffects::TakenOff,
            (0, true) => ResetEffects::Run,
            (0, false) => ResetEffects::Untouched,
            (n, _) => panic!("taken off {n} times"),
        }
    }

    /// `ActionChangeVisibility::Reset` (0x007D44D0): a mapped creature that is active (`IsActive`, CALL at 0x007D44E7) is set
    /// visible (pushed to `SetVisible` 0x007D4220 at 0x007D44EC): one a ChangeVisibility hid is put back in the scene and its
    /// effects run again.
    #[test]
    fn reset_0x007d44d0_an_active_creature_is_shown_again() {
        let effects = reset_visibility(
            paragon_core::world::state::object::ObjectType::Creature,
            |o| o.active = true,
            true,
            1,
        );
        assert_eq!(effects, ResetEffects::Run);
    }

    /// `ActionChangeVisibility::Reset` (0x007D44D0): a mapped creature that is not active is set not visible, so its model in
    /// the scene is taken out and the creature's effects are taken off.
    #[test]
    fn reset_0x007d44d0_an_inactive_creature_is_hidden() {
        let effects = reset_visibility(
            paragon_core::world::state::object::ObjectType::Creature,
            |o| o.active = false,
            false,
            1,
        );
        assert_eq!(effects, ResetEffects::TakenOff);
    }

    /// `ActionChangeVisibility::Reset` (0x007D44D0): the value is `IsActive` (0x00699FA0, +0x2C5 set and +0x421 clear), not the
    /// active byte alone, so an active creature with a deactivation pending is hidden.
    #[test]
    fn reset_0x007d44d0_a_deactivation_pending_counts_as_inactive() {
        let effects = reset_visibility(
            paragon_core::world::state::object::ObjectType::Creature,
            |o| {
                o.active = true;
                o.deactivating = true;
            },
            false,
            1,
        );
        assert_eq!(effects, ResetEffects::TakenOff);
    }

    /// `ActionChangeVisibility::Reset` (0x007D44D0): with no creature mapped (`GetMappedCreature` 0x007CDD10 through
    /// `GetCreatureById` 0x005D58C0, which answers none for an object that is no creature) the actor is set visible (`PUSH 0x1`
    /// at 0x007D44F7), whatever the object's own activity: an inactive placeable in the scene is not hidden.
    #[test]
    fn reset_0x007d44d0_no_mapped_creature_is_shown() {
        let effects = reset_visibility(
            paragon_core::world::state::object::ObjectType::Placeable,
            |o| o.active = false,
            false,
            1,
        );
        assert_eq!(effects, ResetEffects::Untouched, "shown, as it already was");
    }

    /// `ActionChangeVisibility::Reset` (0x007D44D0) runs once for each ChangeVisibility action (each one's destructor,
    /// 0x007DBAE0), but `SetVisible` (0x007D4220) leaves a model already as asked alone: two actions take the effects off once.
    /// An actor with no ChangeVisibility action has no Reset of it.
    #[test]
    fn reset_0x007d44d0_once_for_each_action_changes_what_one_does() {
        let inactive = |o: &mut paragon_core::world::state::activity::Activity| o.active = false;
        let two = reset_visibility(
            paragon_core::world::state::object::ObjectType::Creature,
            inactive,
            false,
            2,
        );
        assert_eq!(two, ResetEffects::TakenOff);
        let none = reset_visibility(
            paragon_core::world::state::object::ObjectType::Creature,
            inactive,
            false,
            0,
        );
        assert_eq!(none, ResetEffects::Untouched);
    }

    /// A scripts double that runs nothing: a bind delivers EVENT_TYPE_CREATURE_ENTERS_DIALOGUE to the module at once
    /// (`BindLookAt` 0x007F2460 at 0x007F25A7), whose handler is no part of `GetAppearanceRecord` (0x007CE5A0).
    struct NoScripts;

    impl paragon_core::conversation::Scripts for NoScripts {
        fn run(&mut self, _: &mut paragon_core::world::World, _: &str, _: u32) -> Result<Option<i32>, String> {
            Ok(None)
        }

        fn plot_flag(&mut self, _: &mut paragon_core::world::World, _: &str, _: i32, _: u32) -> bool {
            false
        }

        fn set_plot_flag(&mut self, _: &mut paragon_core::world::World, _: &str, _: i32, _: bool, _: u32) {}

        fn release_look_at(
            &mut self,
            _: &mut paragon_core::world::World,
            _: u32,
        ) -> Option<paragon_core::conversation::scene_objects::ReleaseShown> {
            None
        }

        fn deliver_now(
            &mut self,
            _: &mut paragon_core::world::World,
            _: u32,
            _: paragon_core::scripting::events::EventData,
        ) {
        }
    }

    /// Fixture: the mapped creature's appearance row, which only its own entity carries.
    const FIXTURE_CREATURE_APPEARANCE: i32 = 41;
    /// Fixture: the mapped creature's gender.
    const FIXTURE_CREATURE_GENDER: i32 = 2;
    /// Fixture: the model an actor's own figure is drawn from.
    const FIXTURE_OWN_MODEL: &str = "own_model";

    /// What a bound cut's actors' appearances are read from, as `EC::Cutscene::Actor::GetAppearanceRecord` (0x007CE5A0) picks
    /// them. The cut has three actors: one mapped to the area's creature (and naming a model of its own besides), one unmapped
    /// with a model that plays, one unmapped with nothing to draw. Each actor answers the appearance its entity carries
    /// ([`crate::world::level::ClipTree`], which `prepare` reads its height from), the template its own figure is drawn from, and
    /// whether it has an entity at all; the last value is the creature's entity.
    fn bound_appearances() -> (Vec<(Option<(i32, i32)>, Option<String>, Option<Entity>)>, Entity) {
        let mut ecs = World::new();
        let mut world = paragon_core::world::World::default();
        let area = world.add(
            paragon_core::world::state::object::ObjectType::Area,
            "area",
            "area",
            world.module(),
            Vec3::ZERO.core(),
        );
        let object = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "guard",
            "guard",
            area,
            Vec3::ZERO.core(),
        );
        crate::scripting::rules::rules_into(&mut ecs, world);
        let creature = crate::scripting::objects::spawn_drawing(
            &mut ecs,
            object,
            (
                Transform::default(),
                crate::world::level::ClipTree {
                    appearance: FIXTURE_CREATURE_APPEARANCE,
                    gender: FIXTURE_CREATURE_GENDER,
                },
            ),
        );
        let plays = || {
            vec![Action {
                start: 0.0,
                stop: 1.0,
                ..action_of(ANIMATION)
            }]
        };
        let cut = Cutscene {
            actors: vec![
                Actor {
                    id: 1,
                    name: "guard".into(),
                    mapping_tag: "guard".into(),
                    model: FIXTURE_OWN_MODEL.into(),
                    actions: plays(),
                    ..blank_actor()
                },
                Actor {
                    id: 2,
                    model: FIXTURE_OWN_MODEL.into(),
                    actions: plays(),
                    ..blank_actor()
                },
                Actor { id: 3, ..blank_actor() },
            ],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        // LoadCutscene's pair for the actor named "guard".
        let mut paired = vec![rules::player::Paired::default(); playing.cut.actors.len()];
        let names: Vec<&str> = playing.cut.actors.iter().map(|a| a.name.as_str()).collect();
        rules::player::bind_object_id_to_actor_by_tag(
            crate::scripting::rules::rules(&ecs),
            &names,
            "guard",
            object,
            &mut paired,
        );
        playing.paired = paired;
        bind_over(&mut ecs, &mut playing);
        let entities: Vec<Option<Entity>> = playing.actors.iter().map(|a| a.entity).collect();
        let answers = entities
            .into_iter()
            .map(|entity| {
                let tree = entity
                    .and_then(|e| ecs.get::<crate::world::level::ClipTree>(e))
                    .map(|t| (t.appearance, t.gender));
                let own = entity.and_then(|e| ecs.get::<Figure>(e)).map(|f| f.template.clone());
                (tree, own, entity)
            })
            .collect();
        (answers, creature)
    }

    /// A one-actor cut whose actor's mapping tag is `tag`, at model level `lod`, bound over a world holding one object of
    /// `kind` with that tag, drawn by an entity of its own; `paired` has LoadCutscene's pair give the actor that object
    /// before the bind. Answers the cut as played, the world (the rules' in it) and the object.
    fn bind_tagged(
        kind: paragon_core::world::state::object::ObjectType,
        tag: &str,
        lod: i32,
        paired: bool,
    ) -> (Playing, World, u32) {
        let mut ecs = World::new();
        let mut world = paragon_core::world::World::default();
        let area = world.add(
            paragon_core::world::state::object::ObjectType::Area,
            "area",
            "area",
            world.module(),
            Vec3::ZERO.core(),
        );
        // The tag is resolved nearest the hero, in the hero's area.
        let hero = world.hero();
        world.put_in_area(hero, area);
        let object = world.add(kind, tag, tag, area, Vec3::X.core());
        crate::scripting::rules::rules_into(&mut ecs, world);
        crate::scripting::objects::spawn_drawing(&mut ecs, object, Transform::default());
        let cut = Cutscene {
            actors: vec![Actor {
                id: 1,
                mapping_tag: tag.into(),
                lod,
                scale: 1.0,
                // The cut keeps every slot but the head's on.
                inventory: 0x37,
                ..blank_actor()
            }],
            ..blank_cut()
        };
        let mut playing = Playing::new("t".into(), cut, (Vec3::ZERO, Quat::IDENTITY), None);
        if paired {
            let mut pair = rules::player::Paired::default();
            rules::player::bind_object_to_actor(crate::scripting::rules::rules(&ecs), object, &mut pair);
            playing.paired = vec![pair];
        }
        bind_over(&mut ecs, &mut playing);
        (playing, ecs, object)
    }

    /// `playing` bound with no scripts over the rules' world in `ecs`, drawn there (the drawings read first, the app's
    /// writes applied after), as a script's cut is.
    fn bind_over(ecs: &mut World, playing: &mut Playing) {
        use bevy::ecs::system::RunSystemOnce;
        let drawn = ecs.run_system_once(|drawings: Drawings| drawings.places()).unwrap();
        let ids = ecs.entity_allocator().build_remote_allocator();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let world = crate::scripting::rules::rules_mut(ecs);
        bind(&mut queue, &ids, playing, world, &mut NoScripts, &[], &drawn, None);
        queue.apply(ecs);
    }

    /// `EC::Cutscene::Actor::Bind` (0x007E36B0): an actor LoadCutscene's pair mapped a creature (+0x1C0 not -1, the JNZ at
    /// 0x007E3716) does not resolve its mapping tag: its creature is bound, and nothing goes into the bound list (which
    /// only the resolution fills, 0x007E385D).
    #[test]
    fn actor_bind_0x007e36b0_a_paired_actor_does_not_resolve_its_tag() {
        let (playing, _, guard) = bind_tagged(
            paragon_core::world::state::object::ObjectType::Creature,
            "guard",
            0,
            true,
        );
        assert_eq!(playing.actors[0].object, Some(guard));
        assert!(playing.henchmen.bound.is_empty());
        let (playing, _, guard) = bind_tagged(
            paragon_core::world::state::object::ObjectType::Creature,
            "guard",
            0,
            false,
        );
        assert_eq!(playing.actors[0].object, Some(guard));
        assert_eq!(playing.henchmen.bound, [guard]);
    }

    /// `EC::Cutscene::Actor::Bind` (0x007E36B0): the bound creature's model is forced to the actor's level (`ForceModelLevel`
    /// 0x007CD160 at 0x007E39C6) before `BindObject` (0x007E3A00), whose `SaveLodState` therefore keeps the forced levels.
    #[test]
    fn actor_bind_0x007e36b0_forces_the_level_before_the_bind_saves_it() {
        /// Fixture: the actor's model level (CutsceneActorLod).
        const LOD: i32 = 2;
        let (_, world, guard) = bind_tagged(
            paragon_core::world::state::object::ObjectType::Creature,
            "guard",
            LOD,
            false,
        );
        let o = crate::scripting::rules::rules(&world).model_state(guard).unwrap();
        assert_eq!(
            o.unavailable_levels,
            paragon_core::rendering::model_lod_level::forced_unavailable_levels(LOD)
        );
        assert_eq!(
            o.saved_unavailable_levels,
            paragon_core::rendering::model_lod_level::forced_unavailable_levels(LOD)
        );
    }

    /// `EC::Cutscene::Actor::Bind` (0x007E36B0): an actor bound a placeable has no model holder (`GetEntity` 0x007CF410 null,
    /// the JZ at 0x007E39C1) and no mapped creature (+0x1C0 is -1, the JZ at 0x007E3BDA): the placeable is the actor's
    /// (`BindObject` for the record's object, 0x007E39ED), but its levels are not forced and no look is set on it.
    #[test]
    fn actor_bind_0x007e36b0_a_placeable_is_bound_with_no_level_forced_and_no_look_set() {
        /// Fixture: the actor's model level (CutsceneActorLod).
        const LOD: i32 = 2;
        let (playing, world, chest) = bind_tagged(
            paragon_core::world::state::object::ObjectType::Placeable,
            "chest",
            LOD,
            false,
        );
        assert_eq!(playing.actors[0].object, Some(chest));
        let w = crate::scripting::rules::rules(&world);
        assert_eq!(w.model_state(chest).unwrap().unavailable_levels, 0);
        assert!(w.creature(chest).is_none(), "a placeable has no look to keep");
    }

    /// `EC::Cutscene::Actor::Bind` (0x007E36B0, 0x007E3BD4..0x007E3C29): a mapped creature's look is cleared of the slots the
    /// actor's inventory byte does not keep: the creature holds that byte for its look while the cut has it.
    #[test]
    fn actor_bind_0x007e36b0_a_mapped_creature_keeps_on_what_the_actors_inventory_byte_keeps() {
        let (_, world, guard) = bind_tagged(
            paragon_core::world::state::object::ObjectType::Creature,
            "guard",
            0,
            false,
        );
        let c = crate::scripting::rules::rules(&world).creature(guard).unwrap();
        assert_eq!(c.cut_worn, Some(0x37));
    }

    /// `EC::Cutscene::Actor::Bind` (0x007E36B0): a mapping tag that resolves to an object neither creature nor placeable leaves
    /// the actor the null model (`BindObjectToActor` 0x007E30B0, 0x007E32F8) with no bind record, so `BindObject` is not
    /// called (0x007E39DD): the object is not the actor's, not frozen, and nothing is drawn; it is still taken (0x007E385D).
    #[test]
    fn actor_bind_0x007e36b0_a_resolved_waypoint_is_neither_drawn_nor_bound() {
        let (playing, _, mark) = bind_tagged(
            paragon_core::world::state::object::ObjectType::Waypoint,
            "mark",
            0,
            false,
        );
        assert_eq!(playing.actors[0].object, None);
        assert_eq!(playing.actors[0].entity, None);
        assert!(playing.froze.is_empty());
        assert_eq!(playing.henchmen.bound, [mark]);
    }

    /// `EC::Cutscene::Actor::GetAppearanceRecord` (0x007CE5A0): an actor mapped to an area's creature (+0x1C0 not -1) answers
    /// that creature's appearance record (the creature's +0x7B0, 0x007CE5BB), never one of a figure of its own, though its
    /// file names a model.
    #[test]
    fn get_appearance_record_0x007ce5a0_a_mapped_actor_answers_its_creatures_appearance() {
        let (answers, creature) = bound_appearances();
        let (tree, own, entity) = &answers[0];
        assert_eq!(*entity, Some(creature));
        assert_eq!(*tree, Some((FIXTURE_CREATURE_APPEARANCE, FIXTURE_CREATURE_GENDER)));
        assert_eq!(*own, None, "no figure of its own is made");
    }

    /// `EC::Cutscene::Actor::GetAppearanceRecord` (0x007CE5A0): an actor with no mapped creature (+0x1C0 is -1) that has a
    /// figure of its own (+0x1E0 set) answers its own record (the actor's +0x1F0, 0x007CE5CB): the figure drawn from its own
    /// model, not the area's creature.
    #[test]
    fn get_appearance_record_0x007ce5a0_an_unmapped_actor_answers_its_own_figures_appearance() {
        let (answers, creature) = bound_appearances();
        let (tree, own, entity) = &answers[1];
        assert!(entity.is_some_and(|e| e != creature));
        assert_eq!(own.as_deref(), Some(FIXTURE_OWN_MODEL));
        assert_ne!(*tree, Some((FIXTURE_CREATURE_APPEARANCE, FIXTURE_CREATURE_GENDER)));
    }

    /// `EC::Cutscene::Actor::GetAppearanceRecord` (0x007CE5A0): an actor with neither a mapped creature nor a figure of its
    /// own answers no record (0x007CE5D2), and `GetHeight` (0x007CE5E0) then gives [`DEFAULT_HEIGHT`].
    #[test]
    fn get_appearance_record_0x007ce5a0_an_actor_with_neither_answers_no_record() {
        let (answers, _) = bound_appearances();
        assert_eq!(answers[2], (None, None, None));
        assert_eq!(
            paragon_core::conversation::cutscene::actor::get_height(Acted::default().height),
            DEFAULT_HEIGHT
        );
    }
}
