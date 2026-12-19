use super::on_entity;
use crate::conversation::cutscene::playing::{quat, stage_pose};
use crate::conversation::cutscene::stage::apply_henchman_actions;
use crate::conversation::cutscene::{Acting, Figure, Playing, Released};
use crate::creature::clipset::ClipSet;
use crate::creature::pose_gate::DormantAnimation;
use crate::vector::{ToCore, ToGlam};
use bevy::ecs::entity::RemoteAllocator;
use bevy::ecs::world::CommandQueue;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::conversation::cutscene::cutscene_player::{BindRecord, CutscenePlayer};
use paragon_core::conversation::cutscene::{self as rules, step};
use paragon_core::conversation::participants::{Participants, bind_object, erase, release_effects};
use paragon_formats::cutscene::Actor;

/// Binds a cut's actors: a mapped one to the area's creature (made active and shown, the module told, its commands
/// cleared, held from its update), any other that moves or plays to a figure of its own. Each mapped actor's bind is
/// `CutscenePlayer::BindObject`'s (its call of `BindLookAt` at 0x007CF3B8). An actor LoadCutscene's pairs gave an
/// object (`Playing::paired`) is bound to it; `owner` is the cut's `OWNER` entry, a line's cut's alone. `drawn` is each
/// object's drawing and place ([`Drawings::places`]); what the bind writes to the app goes to `queue`, its figures'
/// entities from `ids`.
pub(in super::super) fn bind(
    queue: &mut CommandQueue,
    ids: &RemoteAllocator,
    playing: &mut Playing,
    world: &mut paragon_core::world::World,
    scripts: &mut dyn paragon_core::conversation::Scripts,
    owner: &[(String, u32)],
    drawn: &HashMap<u32, (Entity, Transform)>,
    mut participants: Option<&mut Participants>,
) {
    // Crust actors (`Actor::Bind` 0x007E38C0..0x007E38F7) reference another actor by id, which may appear later in
    // `bind_order`, so resolve their parent entities once all other actors have been bound.
    let mut pending_crusts: Vec<(usize, String, f32, u32)> = Vec::new();
    // In the list's order as state 1 binds (0x007E3E20, after the moves at 0x007E3DD8): a `HENCHMAN` actor takes the
    // party's next member in that order. An actor LoadCutscene mapped is not resolved (`Actor::Bind` 0x007E36B0
    // resolves only while its +0x1C0 is -1).
    for &i in &playing.bind_order {
        let actor = &playing.cut.actors[i];
        let acted = &mut playing.actors[i];
        let mut pair = playing.paired.get(i).copied().unwrap_or_default();
        // An actor LoadCutscene mapped nothing resolves its mapping tag, and what it finds goes through
        // `BindObjectToActor` (CALL 0x007E3847): a creature or a placeable is bound, any other object leaves the null
        // model.
        if pair.object().is_none()
            && let Some(found) = rules::player::bound_object(world, &actor.mapping_tag, owner, &mut playing.henchmen)
        {
            rules::player::bind_object_to_actor(world, found, &mut pair);
        }
        if let Some(object) = pair.object() {
            // BindObjectToActor (0x007E30B0) keeps a record even without a model. Actor::Bind
            // (0x007E36B0) calls BindObject on that record independently of GetEntity.
            let drawing = drawn.get(&object).copied();
            let mut henchman_bound = false;
            if let Some((entity, at)) = drawing {
                acted.bind_drawing(entity, object, at);
                // Keep a standing turn begun at conversation entry through release (+0x130).
                if let Some(o) = world.place_mut(object) {
                    o.set_facing(at.rotation.to_euler(EulerRot::ZYX).0.to_degrees());
                }
            } else {
                acted.object = Some(object);
            }
            record_bind(&mut playing.player, actor, object, world);
            // The mapped creature (+0x1C0), which alone has a model holder (`GetEntity` 0x007CF410) and a look: a
            // placeable's actor has its model only (+0x154).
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
            // BindObject (0x007CF390): through the conversation's participants for a line's cut, which bind a creature
            // the first time only (BindParticipant 0x007F1E90); BindLookAt (0x007F2460) direct for a script's. A
            // participant is frozen while it is listed (participants.rs), so only a script's cut's actor is given its
            // update back at its release. A participant's barks it ends go to `World::bark_clears`, taken by
            // dialogue.rs in the same frame.
            let script_cut = participants.is_none();
            if bind_object(world, scripts, participants.as_deref_mut(), object) && script_cut {
                playing.froze.push(object);
            }
            // `ForceModelLevel` (0x007CD160) on the model `GetEntity` gives (0x007CF410: a mapped creature's;
            // `GetEntity` answers none for a placeable's actor, 0x007E39C1). Improvement over the exe: `Actor::Bind`
            // (0x007E36B0) calls `ForceModelLevel` (0x007E39C6) before `BindObject` (0x007E3A00), so `SaveLodState`
            // (0x006952A0) saves the forced levels and the release's `RestoreLodState` (0x006952C0) leaks them (#467).
            // Applied after `bind_object`, the pre-cut state is saved and restored (pinned by
            // `actor_bind_saves_pre_cut_lod_before_forcing_and_restores_on_release`).
            if mapped && let Some(m) = world.model_state_mut(object) {
                m.unavailable_levels = paragon_core::rendering::model_node::force_model_level(actor.lod).unavailable;
            }
            // Whether its model is in the scene as bound: `Actor::SetVisible` tests the scene's list itself (its CALL
            // at 0x007D4358, 0x007D4363), so a creature still out of it is so here too. Read after the bind, whose
            // `BindLookAt` shows it (0x007F24C5); a participant bound again is not shown again.
            acted.out_of_scene = !world.model_state(object).is_some_and(|o| o.scene.listed());
            // The end of Actor::Bind (UpdatePoseTransition 0x007CE490, called at 0x007E3CF4, once per actor): the
            // creature's record takes the actor's ambient pattern for the release to restore (0x007F0790, the store at
            // 0x007CE4DA), and the pose before, the loop's offset and the transition come of its pose and loop time
            // ([`paragon_core::conversation::cutscene::follower_ani_hack::PoseTimer::update_pose_transition`]). Whether
            // `ApplyFollowerAniHack` strips the actor is known once its tree is ([`prepare`]), which makes the
            // transition again from the record as found here.
            if !acted.pose_bound {
                let record = participants.as_deref_mut().and_then(|p| {
                    p.set_ambient(object, actor.ambient_anim);
                    p.pose_record(object)
                });
                acted.record_found = record.as_deref().copied();
                acted.bind_pose(record);
            }
            if let Some((entity, at)) = drawing {
                on_entity(queue, entity, take_drawing(at, actor.scale, !mapped));
            }
            // A mapped creature never gets the actor's substitute model (0x007E3862).
            // A placeable with no model can still use the actor's own.
            if mapped || drawing.is_some() {
                if henchman_bound {
                    apply_henchman_actions(&mut playing.cut, i);
                    playing.plain = None;
                }
                continue;
            }
        }
        // An actor with no creature of the area's ends its bind the same way, with no participant record.
        if !acted.pose_bound {
            acted.bind_pose(None);
        }
        // `Actor::Bind` (0x007E36B0, daodecomp CutscenePlayer.cpp:1220-1306) makes the model of any actor that names
        // one (including effect models `fx*`, `vfx_height_fog_p`, and `base_light`), or the figure of its template,
        // and adds it to the scene, tracks or not: one placed by a JumpToPlace alone, or standing at its origin, is
        // drawn. A camera's and the master's model, `tools_null`, is made like any other, so a crust can ride it.
        // A pair that made the model the null one (`BindObjectToActor` 0x007E32F8) leaves nothing to draw:
        // `Actor::Bind` makes the model its name gives before it looks at the template (0x007E3862 on, core's rule).
        let Some(own) = rules::player::bind_own_model(&actor.model, &actor.creature) else {
            continue;
        };
        if pair.null_model {
            continue;
        }
        let template = match own {
            // A name works with or without its extension: as given, then with `.mmh` (Actor::Bind 0x007E38EF through
            // CreateModelNode 0x005275C0, `.mmh` at 0x00AF6C70); the figure's files are named by adding it.
            rules::player::OwnModel::Model => actor.model.trim_end_matches(".mmh").to_owned(),
            rules::player::OwnModel::Figure => actor.creature.trim_end_matches(".utc").to_owned(),
        };
        if own == rules::player::OwnModel::Model
            && let Some(target_id) = actor.crust_target
        {
            pending_crusts.push((
                i,
                template,
                rules::player::bind_model_scale(actor.scale).unwrap_or(1.0),
                target_id,
            ));
            continue;
        }
        // Drawn where its origin puts it until its tracks say otherwise.
        let (stage_at, stage_turn) = playing.player.stage();
        let (at, turn) = stage_pose(
            (stage_at.glam(), stage_turn.glam()),
            actor.origin_position,
            actor.origin_orientation,
        );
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
                    .then(|| paragon_core::rendering::model_node::force_model_level(actor.lod).level),
                scale: rules::player::bind_model_scale(actor.scale),
                bare_model: own == rules::player::OwnModel::Model,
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
    // Crust actors (`Actor::Bind` 0x007E38C0..0x007E38F7): made over their parent actor's model handle, which is
    // none where the parent has no model; omitted only where the cutscene has no actor of that id (`FindActorById`,
    // `JZ` at 0x007E38CE).
    for (i, template, scale, target_id) in pending_crusts {
        let Some(parent) = playing.cut.actors.iter().position(|a| a.id == target_id) else {
            continue;
        };
        let target = playing.actors[parent].entity;
        let entity = ids.alloc();
        let name = format!("cutscene crust {}", playing.cut.actors[i].name);
        queue.push(move |world: &mut World| {
            let bundle = (
                Name::new(name),
                Transform::IDENTITY,
                Visibility::default(),
                Acting,
                crate::render::vfx::CutsceneEffect {
                    model: template,
                    scale,
                    crust_target: target,
                },
                crate::render::vfx::CutsceneVfxDrive::default(),
            );
            if let Err(e) = world.spawn_at(entity, bundle) {
                warn!("cutscene crust: {e}");
            }
        });
        playing.actors[i].entity = Some(entity);
        playing.actors[i].figure = true;
    }
    // Each actor's bind ends by telling each of its actions it is bound (`Actor::Bind`'s loop at 0x007E3A35, the
    // action's slot +0x20): a JumpToPlace that starts at or before 0 puts its actor at its place at once (core's
    // `step::action_jump_to_place_on_bind`, 0x007CD3C0). The place rests on the stage, its file and the ground alone,
    // and the henchman's actions are applied before its own actions are told, so all the actors are told after the
    // pass.
    let random = std::cell::Cell::new(*world.random());
    let grid = crate::movement::walk::shown_grid_in(world.ecs());
    let ground = world.ecs().get_resource::<crate::movement::ground::Ground>();
    playing.with_step_ctx(&random, grid, ground, |ctx, _, actors, _| {
        for (a, acted) in actors.iter_mut().enumerate() {
            for n in 0..ctx.actors[a].actions.len() {
                step::action_jump_to_place_on_bind(ctx, a, n, &mut acted.state);
            }
        }
    });
    *world.random_mut() = random.get();
    // A line's cut, its actors bound, removes its conversation's marked participants (`CutscenePlayer::Update` state 1,
    // CALL `RemoveMarkedParticipants` 0x007F12E0 at 0x007E4196 where +0x23C is set): the previous cut's actors this one
    // did not bind again, and those `MakeLineCutscene` released, are let go and leave the list, so are no longer
    // frozen.
    if let Some(participants) = participants {
        let (released, erased) = participants.remove_marked();
        release_effects(world, scripts, &released);
        erase(world, &erased);
    }
    suspend_area(world, playing);
    debug!(
        "cutscene {}: {} actors bound to the area's creatures, {} figures",
        playing.name,
        playing.actors.iter().filter(|a| a.object.is_some()).count(),
        playing.actors.iter().filter(|a| a.figure).count()
    );
}

/// Take the drawing as soon as it exists, including one built after BindLookAt activated the object.
pub(in super::super) fn take_drawing(at: Transform, scale: f32, placeable: bool) -> impl FnOnce(EntityWorldMut) {
    move |mut e| {
        // A rebind supersedes Released before settle can replace the new pose with the pause.
        e.remove::<Released>().insert(Acting);
        if let Some(scale) = rules::player::bind_model_scale(scale) {
            e.insert(at.with_scale(Vec3::splat(scale)));
        }
        if placeable {
            hold_trees(&mut e);
        }
    }
}

/// The bind record of an actor's world object (`BindObjectToActor` 0x007E30B0): the object's place and facing as the
/// world holds them now, the actor's `FinalPos` and `FinalOri`, and whether the end puts it back (`Actor::Bind`
/// 0x007E36B0).
pub(in super::super) fn record_bind(
    player: &mut CutscenePlayer,
    actor: &Actor,
    object: u32,
    world: &paragon_core::world::World,
) {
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

/// BindObjectToActor (0x007E30B0) keeps a placeable's gameplay trees while
/// BindLookAt (0x007F2460) removes them. The cut plays on its own graph.
#[derive(Component)]
struct HeldTrees {
    original: Option<(AnimationGraphHandle, AnimationPlayer)>,
    clips: Option<ClipSet>,
    overlay: Option<crate::scripting::body_overlay::BodyOverlay>,
    dormant: Option<DormantAnimation>,
}

fn hold_trees(e: &mut EntityWorldMut) {
    if e.contains::<HeldTrees>() {
        return;
    }
    let original = e.take::<(AnimationGraphHandle, AnimationPlayer)>();
    // The distance pause belongs to this player. The pose gate must see it again on release.
    let dormant = e.take::<DormantAnimation>();
    // Keep ClipSet installed: removing it would also remove the object's PlayingRows.
    let clips = e.get_mut::<ClipSet>().map(|mut set| std::mem::take(&mut *set));
    // Reset BodyOverlay so its cached AnimationNodeIndex from the old graph cannot address the fresh cutscene graph.
    let overlay = e
        .get_mut::<crate::scripting::body_overlay::BodyOverlay>()
        .map(|mut overlay| std::mem::take(&mut *overlay));
    let graph = e.world_scope(|world| {
        world
            .get_resource_or_init::<Assets<AnimationGraph>>()
            .add(AnimationGraph::new())
    });
    e.insert((
        HeldTrees {
            original,
            clips,
            overlay,
            dormant,
        },
        AnimationGraphHandle(graph),
        AnimationPlayer::default(),
    ));
}

/// Restore the complete gameplay state at teardown (~CutscenePlayer 0x007E10A0).
pub(super) fn give_back_trees(e: &mut EntityWorldMut) {
    if let Some(HeldTrees {
        original,
        clips,
        overlay,
        dormant,
    }) = e.take::<HeldTrees>()
    {
        e.remove::<crate::creature::figure::CutPrepared>();
        if let Some(original) = original {
            e.insert(original);
        } else {
            e.remove::<(AnimationGraphHandle, AnimationPlayer)>();
        }
        if let Some(dormant) = dormant {
            e.insert(dormant);
        }
        if let Some(clips) = clips {
            e.insert(clips);
        }
        if let Some(overlay) = overlay {
            e.insert(overlay);
        }
    }
}

/// `CutscenePlayer::Update` state 2 (0x007E3F4A-0x007E4017): with the flags byte +0x99's bit 1 set, as `Start`
/// 0x007CD0D0 sets it, the area suspended with `emit` 1 (0x007E3F76, `CCArea::SuspendForCutscene` 0x0067C980:
/// [`paragon_core::world::creature::room_visibility::suspend_for_cutscene`]; its rooms are world/rooms.rs'), then, with
/// bit 2 clear, every projectile cleared with no impact (`ClearProjectiles` 0x00442940:
/// [`paragon_core::game::combat::projectile_manager::clear_projectiles`]) and each object the player bound shown (slot
/// 0x134 with 1, 0x007E4089-0x007E409F). Bit 2 is zero from the constructor (`CutscenePlayer::CutscenePlayer` stores 0
/// at +0x99) and no method sets it (the setters read are 0x007CD010 for bit 0 and `Start` for bit 1), so the branch is
/// always this one. The area is the player's own (+0x0), which `CutscenePlayer::Load` (0x007E1A00-0x007E1A5E) takes
/// from `CCModule::CurrentArea` (0x005FE470, [`paragon_core::game::party::selection::current_area`]) when the cut is
/// made; the same area stands when it starts. Then, for a script's cut (state 2's `if (!conversation)`), each bound
/// placeable's `AIUpdate(0)` (`CCPlaceable::AIUpdate` 0x0074D8C0), which hides it again where its rooms are unseen:
/// asked of the rooms' pass at once ([`crate::world::rooms::AiUpdateNow`]).
pub(super) fn suspend_area(world: &mut paragon_core::world::World, playing: &Playing) {
    if let Some(area) = paragon_core::game::party::selection::current_area(world) {
        paragon_core::world::creature::room_visibility::suspend_for_cutscene(world, area, true);
    }
    paragon_core::game::combat::projectile_manager::clear_projectiles(world);
    for object in playing.actors.iter().filter_map(|a| a.object) {
        paragon_core::world::creature::room_visibility::set_shown_in_room(world, object, true);
    }
    if playing.line.is_none() {
        let placeable = |o: &u32| {
            world
                .get(*o)
                .is_some_and(|o| o.kind == paragon_core::world::state::object::ObjectType::Placeable)
        };
        let bound: Vec<u32> = playing
            .actors
            .iter()
            .filter_map(|a| a.object)
            .filter(placeable)
            .collect();
        for object in bound {
            world.ecs_mut().write_message(crate::world::rooms::AiUpdateNow(object));
        }
    }
}
