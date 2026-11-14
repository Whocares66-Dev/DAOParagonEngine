//! Each creature's current command carried out on its entity, step by step (`carry_out`): moves, turns, waits, a
//! conversation begun, a placeable used, a command a load put back resumed; and the creature's combat or exploring
//! stance and its being drawn as active.

use super::attack::{Attacking, Body};
use super::install_data::InstallData;
use super::interact;
use super::move_update;
use super::multi_move;
use super::performer::effects::executing_effect;
use super::performer::{BLEND, MOVE_BLEND, Performer, play_overlay_animation, sheathing, step_animation};
use super::route::{Searching, Then, mover_of, step_search};
use super::{FAILED, ScriptCache, ScriptObject, ScriptTrace, ScriptWorld, creature_clock, with_functions};
use crate::creature::clipset::{ClipSet, PAUSE_ROW};
use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use paragon_core::approach::{TIMEOUT, fighting};
use paragon_core::carry_out::{self, Resume, resume_of};
use paragon_core::performing::{run_flag, runs};
use paragon_core::{
    ATTACK, CommandData, FLY, INTERACT, JUMP_TO_LOCATION, JUMP_TO_OBJECT, MOVE_TO_LOCATION, MOVE_TO_OBJECT,
    MOVE_TO_POINTS, PLAY_ANIMATION, PlayingAnimation, SHEATHING, START_CONVERSATION, SUCCESSFUL, SWITCH_WEAPON_SETS,
    TURN, USE_ABILITY, USE_OBJECT,
};

/// The movement paths the script world cleared (`World::path_clears`: `MovementPath::Clear` 0x00A62F30, which `CCCreature::RemoveFromArea`
/// 0x006B6E60 runs on a creature's `Movement` at 0x006B6E93): the walker's path and search dropped where it stands, no stop asked
/// (`Walker::clear_path`). A creature with no walker here (not drawn) has no path to clear.
pub(super) fn clear_paths(
    mut world: ResMut<ScriptWorld>,
    mut creatures: Query<(&ScriptObject, &mut crate::world::level::Walker)>,
) {
    if world.0.path_clears.is_empty() {
        return;
    }
    let asked = std::mem::take(&mut world.0.path_clears);
    for (object, mut walker) in &mut creatures {
        if asked.contains(&object.0) {
            walker.clear_path();
        }
    }
}

/// A creature in combat (its combat state set) stands and moves as its combat trees have it: their
/// pause its idle, their run its move at the appearance's Game_CbtSpeed (the engine's combat
/// movement, apr_base); out of combat its exploring pause and walk again. An idle creature takes up
/// the new idle at once; one under way keeps its clip until its command ends. The hero's walk cycle
/// and pause are walk.rs's (its Walker's), swapped the same way.
pub(super) fn stance(
    mut world: ResMut<ScriptWorld>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Performer,
        &mut crate::world::level::Walker,
        &mut AnimationPlayer,
        &mut ClipSet,
        Option<&crate::world::level::ClipTree>,
    )>,
    weapons: crate::creature::figure::Figured<&crate::world::level::Weapons>,
    install: Option<Res<crate::world::level::Install>>,
    pass: Res<super::world_pass::PassCreature>,
    mut replays: MessageWriter<super::performer::ReplayRow>,
) {
    let now = creature_clock(&world);
    let mut turn = creatures.iter_many_mut(&pass.entities);
    while let Some(item) = turn.fetch_next() {
        // An entity of the creature that is not of this query (no performer, a stale drawing) is passed by.
        let Ok((entity, object, mut performer, mut walker, mut player, mut transitions, clip_tree)) = item else {
            continue;
        };
        let weapons = weapons.of(entity);
        let Some(o) = world.0.get(object.0) else { continue };
        // The dead change no stance: their clips are `die`'s (Die, then Dead), which a pause of the exploring idle, played
        // as combat ended with the death, cut after 36 ms to 80 ms (#139), and no Sheathing is queued for them.
        if world.0.creature_dead(object.0) {
            continue;
        }
        let unsheathed = paragon_core::weapons_drawn(o);
        let template_drawn = o.state.get(paragon_core::TEMPLATE_DRAWN).copied().unwrap_or(0) != 0;
        if !performer.stance_known {
            // The creature's load (`stance_at_load`).
            performer.stance_known = true;
            performer.stance_wanted = carry_out::stance_at_load(
                o.state.get("combat_state").copied().unwrap_or(0),
                template_drawn,
                unsheathed,
            );
        }
        // A humanoid (IsHumanoid: the draw and sheathe are its alone, DAOLib dev/ANIMATION.md), or one drawn
        // with weapon models, which only humanoids carry.
        let humanoid = o.state.get("humanoid").copied().unwrap_or(0) != 0 || weapons.is_some();
        // The mover's state (+0xB20) is not 0 (`Walker::sound_state`), the flag both functions test (0x006ABC4E, 0x006ABB30).
        let mover_moving = walker.sound_state() != 0; // `CMP [ESI+0xB20]` at 0x006ABC4E
        // What each change of state does, in the order made (`CCCreature::SetCombatState` 0x006AE0A0 calls `EnterCombat`
        // 0x006ABA40 for a 1 or `LeaveCombat` 0x006ABBF0 for any other value at every change of the stored int, 0x006AE0B7,
        // which queue the enter, exit, draw or sheathe or play the overlay, and ask the trees): core files each change
        // (`World::combat_changes`), taken here at the creature's turn.
        let mut changes = Vec::new();
        world.0.combat_changes.retain(|&(c, v)| {
            if c == object.0 {
                changes.push(v);
            }
            c != object.0
        });
        for value in changes {
            // The draw is the enter's, run for the value 1 alone, as IsInCombat (0x006A2580) reads it.
            let fighting = value == 1;
            let Some(o) = world.0.get(object.0) else { break };
            let seen = carry_out::CombatSeen {
                humanoid,
                weapons_drawn: paragon_core::weapons_drawn(o), // CALL 0x006ABA79, 0x006ABC41
                has_current: o.current.is_some(),
                moving: mover_moving,
                kept: template_drawn,
            };
            // `CCObject::IsAnimationActive` (0x00694E20): the row's clip has weight, as the playing animation or the overlay under way.
            let playing = transitions.row(); // GetPlayingAnimation 0x006956B8: the recorded +0x13C
            let drawing = performer.drawing;
            let active = |row: i32| is_animation_active(playing, drawing, row, now); // CALL 0x006ABC5B, 0x006ABC6C
            let change = if fighting {
                carry_out::enter_combat(seen, active) // CALL 0x006AE0B9
            } else {
                carry_out::leave_combat(seen, active) // CALL 0x006AE0C0
            };
            match change.draw {
                carry_out::Draw::Animation(row) => {
                    // Override -1: commands.gda's row of the PlayAnimation (14), read through the install's data (0x0073CD10).
                    let data = install.as_ref().map(|i| InstallData::new(&i.0, None));
                    let mut f = paragon_core::Functions::new(&mut world.0);
                    f.data = data.as_ref().map(|d| d as &dyn paragon_core::Data);
                    let command = if row == carry_out::ENTER {
                        carry_out::enter_command()
                    } else {
                        carry_out::exit_command()
                    };
                    paragon_core::queue_new_command(&mut f, object.0, command, -1, true); // CALL 0x006ABBC9, 0x006ABD8C
                }
                carry_out::Draw::Overlay(row) => {
                    // `PlayOverlayAnimation(row, 0, 3.0)` alone (0x006ABB30's call, 0x006ABC85's): the trees are `change.trees`.
                    let draw = row == carry_out::OVERLAY_DRAW;
                    play_overlay_animation(&world.0, &mut performer, &mut player, object.0, draw, now); // CALL 0x006ABC89
                }
                carry_out::Draw::Sheathing => {
                    let random = performer.random();
                    world
                        .0
                        .add_command(object.0, carry_out::sheathing_command(fighting, random));
                }
                carry_out::Draw::None => {}
            }
            if let Some(wanted) = change.trees {
                performer.stance_wanted = wanted;
            }
        }
        if performer.stance_wanted == performer.in_combat() {
            continue;
        }
        let fighting = performer.stance_wanted;
        let Some(to) = (if fighting {
            performer.fighting
        } else {
            performer.exploring
        }) else {
            continue;
        };
        // The animation playing (AnimBase +0x13C) and the file its row comes from, before and after the trees' order changes: the
        // exe replays it where the tree it is found in changed (0x006A82DA), whatever the animation is, and not otherwise.
        // The recorded row (`GetPlayingAnimation` 0x006956B8): the movement controller's 0 while it walks, which no tree holds.
        let current = transitions.row(); // SetCombatTrees reads +0x13C at 0x006A80FF
        let file_of = |performer: &Performer, row: i32| {
            install
                .as_ref()
                .zip(clip_tree)
                .and_then(|(i, tree)| super::performer::row_file(&i.0, tree, performer, row))
                .map(|(file, _)| file)
        };
        let before = current.and_then(|row| file_of(&performer, row));
        // `SetCombatTrees` (0x006A7F30): the list's moves with the creature's modes, and the combat flag. An appearance whose
        // ModelTree or CombatModelTree is empty has its trees left alone and nothing replayed (0x006A82DA is not reached).
        let mut trees_touched = false;
        if let Some((i, tree)) = install.as_ref().zip(clip_tree) {
            let data = InstallData::new(&i.0, None);
            let appearance = paragon_core::animation::trees::AppearanceTrees::of(&data, tree.appearance);
            trees_touched = !appearance.model.is_empty() && !appearance.combat_model.is_empty();
            let modes = paragon_core::animation::trees::mode_trees(&world.0, &data, object.0);
            performer.clips.arrange(
                |t| t.set_combat_trees(fighting, &appearance, &modes),
                |set, row| super::performer::tree_file(&i.0, tree, set, row),
            );
        }
        performer.clips.set_combat_flag(fighting);
        let after = current.and_then(|row| file_of(&performer, row));
        // The root tree name of the animation playing, before and after (0x006A82DA), for the pause row as for any other: its
        // clip is that of the first tree of the list that has it.
        let replay = current.filter(|_| {
            trees_touched && paragon_core::performing::combat_trees_replay(before.as_deref(), after.as_deref()) // SetWeaponState's call of SetCombatTrees, 0x007A5020
        });
        performer.pause = to.pause;
        if performer.walk.is_some() {
            performer.walk = to.walk;
            performer.run = to.run;
        }
        if walker.walk.is_some() {
            walker.walk = to.walk.map(|(node, _)| node);
            walker.run = to.run.map(|(node, _)| node);
            walker.pause = Some(to.pause);
        }
        walker.walk_speed = to.speed;
        walker.clip_speed = to.clip_speed;
        walker.run_speed = to.run_speed;
        walker.run_clip_speed = to.run_clip_speed;
        match replay {
            Some(row) if row == crate::creature::clipset::PAUSE_ROW => {
                let blend =
                    std::time::Duration::from_secs_f32(1.0 / paragon_core::performing::COMBAT_TREES_REPLAY_BLEND);
                transitions.play(&mut player, PAUSE_ROW, to.pause, blend).repeat();
            }
            Some(row) => {
                replays.write(super::performer::ReplayRow { object: object.0, row });
            }
            None => {}
        }
    }
}

/// Whether an object's room lets its model be drawn:
/// - A creature by its shown-in-room flag as `CCObject::ApplyShownInRoomFlag` (0x0069A7A0) reads it, through the creature's
///   `GetShownInRoom` (vtable +0x138, CALL at 0x0069A7CF, `paragon_core::shown_in_room`: the room's darkness below 0.7, and
///   a stealthed creature outside the party not shown). The function sets (slot +0x9C, 0x0069A8B5) or clears (slot +0xA0,
///   0x0069A8E5) flag 1 on every graphics object the creature lists (`CCCreature::AppendModelObjects` 0x006B7330, vtable
///   +0x1BC, CALL at 0x0069A7F5: its model and its two wielded weapons) and on each of its effects' (render/vfx/emitter.rs).
///   With the flag cleared the object's nodes leave the visibility query (DAOLib dev/COLLISION.md, "Show"), so the creature
///   is not drawn in a room seen before or never seen. Its scripts and AI run on.
/// - Any other object by its room (world/rooms.rs): not drawn in a room the party has never seen.
pub(crate) fn shown_in_its_room(
    world: &paragon_core::World,
    rooms: &paragon_core::room_rules::RoomVisibility,
    object: u32,
) -> bool {
    if world
        .get(object)
        .is_some_and(|o| o.kind == paragon_core::ObjectType::Creature)
    {
        paragon_core::shown_in_room(world, object)
    } else {
        !rooms.hidden.contains(&object)
    }
}

/// What the scripts made active (SetObjectActive) is drawn, the inactive hidden; what they
/// destroyed (DestroyObject) hidden too (sf-creatures: the entity is kept, only not drawn).
pub(crate) fn show_active(
    world: Res<ScriptWorld>,
    rooms: Res<crate::world::rooms::RoomVisibility>,
    mut objects: Query<(
        &ScriptObject,
        &mut Visibility,
        Has<crate::conversation::cutscene::CutHidden>,
        Has<crate::conversation::line_camera::ShotHidden>,
        Option<&mut crate::creature::update_gate::UpdateGate>,
    )>,
) {
    // Every frame: a cut's ChangeVisibility (CutHidden) comes and goes without the world changing.
    for (object, mut visibility, cut_hidden, shot_hidden, gate) in &mut objects {
        // Out of the scene (the band pass's show distance, or a deactivation, `SetActive` 0x00698CD0 hiding it as the pass does,
        // once its fade is over: `paragon_core::drawn`), or hidden by its room, it is not drawn; its scripts and AI run on.
        let wanted = if paragon_core::drawn(&world.0, object.0)
            && shown_in_its_room(&world.0, &rooms, object.0)
            && !cut_hidden
            && !shot_hidden
        {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != wanted {
            // `SetVisible(true)` stores the throttle's wake-up value: the next update runs at once (0x006A5200).
            if wanted == Visibility::Inherited
                && let Some(mut gate) = gate
            {
                gate.wake();
            }
            *visibility = wanted;
        }
    }
}

/// The parts of `carry_out` that are not the creature's update, for every creature each frame before the creatures' updates:
/// a shot's arrows in flight (their own objects' update, `CProjectile` 0x007E9170), and the living's movement tick, the
/// client pass's (`ClientAIMaster::Update` 0x0064A2D0, slot 0x160's `UpdateMovement` 0x006BB890), which
/// `GameModeController::Update` (0x00641F90) runs before `World_Update`.
pub(crate) fn carry_out_frame(
    time: Res<Time>,
    mut grid: Option<ResMut<crate::movement::walk::Grid>>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &mut Transform,
        &mut crate::world::level::Walker,
        Option<&mut crate::creature::root_motion::RootMotion>,
        Option<&crate::creature::update_gate::UpdateGate>,
        Option<&crate::world::level::ClipTree>,
    )>,
    mut trace_lines: ResMut<ScriptTrace>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut projectile_sounds: MessageWriter<crate::audio::creature_sound::ProjectileSound>,
    mut arrows_seen: MessageWriter<crate::render::arrows::ArrowSeen>,
) {
    let now = creature_clock(&world);
    // RequestPath lifts and puts back a mover's stamp in place (`route::request_path`): not a change the grid's other readers
    // are told of, as the stamps' own sync's are not (`creature_stamps::sync`).
    let mut grid = grid.as_mut().map(|g| g.bypass_change_detection());
    let trace = super::script_trace();
    let mut shots = Vec::new();
    let mut arrows = Vec::new();
    // The walkers the dialogue mode's leave let go have their wait's timer set to 0 (`GameModeDialog::Leave` 0x006910D0's loop over
    // +0x2F4), before the creature's movement tick below counts it.
    let released = world.0.take_released_walkers();
    for (_, object, mut performer, mut player, mut transitions, _, mut walker, _, gate, _) in &mut creatures {
        if released.contains(&object.0) {
            performer.blocked.release();
        }
        // A shot's arrows away fly on as their own objects (`CProjectile`, 0x007E9170), the shooter's state whatever it is:
        // dead, held or between commands.
        if !performer.arrows_away.is_empty() && !world.0.world_held() {
            Attacking {
                ground: ground.as_deref(),
                now,
                ms: 0.0,
                grid: grid.as_deref_mut(),
                world: &mut world,
                install: &install.0,
                cache: &mut cache,
                talks: talks.as_deref(),
                trace: &mut trace_lines,
                log: trace,
                shots: &mut shots,
                arrows: &mut arrows,
                // An arrow's flight and strike ask no root motion (only a swing and a turn attack do).
                motions: &mut Vec::new(),
            }
            .fly_arrows(object.0, &mut performer);
        }
        // sf-creatures: the dead do nothing (their death is `die`'s).
        if world.0.creature_dead(object.0) {
            continue;
        }
        // The creature's movement tick (`CCCreature::UpdateMovement` 0x006BB890, slot 0x160's, the living's): its blocked state
        // counted down in the update's whole milliseconds (`ftol(dt x 1000)` at 0x006BB8B0, which truncates; the dt is the
        // throttle's, `ThrottleUpdate` 0x006A5200: all the time since the last passing frame). Slot 0x160 is the client update
        // of every listed object, so a conversation's participant (World.frozen), whom `CCCreature::Update` skips, goes on
        // counting; only a held world, a pause or a mode that does not run the world stops it. A wait for a creature in its
        // way with time left drops a walk under way (0x006A2A20: the path's data zeroed, the movement state 0), the creature
        // standing where it is, its goal kept for the search after.
        let tick_dt = (!world.0.client_update_held())
            .then(|| crate::creature::update_gate::UpdateGate::dt(gate, time.delta_secs()))
            .flatten();
        if let Some(dt) = tick_dt
            && performer.blocked.tick(paragon_core::movement::controller_ms(dt))
            && walker.next < walker.path.len()
        {
            // A move keeps its goal for the search after; an approach (an attack's, an ability's) keeps its own.
            if performer.moving {
                performer.held = walker.path.last().copied().glam();
            }
            trace_lines.push(format!(
                "{now:.2} s: object {} waits for a creature in its way",
                object.0
            ));
            walker.stop_movement(true);
            let pause = performer.pause;
            transitions.play(&mut player, PAUSE_ROW, pause, BLEND).repeat();
        }
    }
    projectile_sounds.write_batch(shots);
    arrows_seen.write_batch(arrows);
}

/// The current command of the creature whose turn it is in the world pass ([`super::world_pass::PassCreature`]) carried
/// out: its update's command step (`CCObject::StepCommands` 0x0073D320, the last call of `CCCreature::Update`), after the
/// step's head has ended a finished success (`paragon_core::end_finished_command`, in the turn); a failure ends at once.
/// Begun when there is one and nothing under way or finished.
pub(crate) fn carry_out(
    mut commands: Commands,
    time: Res<Time>,
    mut grid: Option<ResMut<crate::movement::walk::Grid>>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &mut Transform,
        &mut crate::world::level::Walker,
        Option<&mut crate::creature::root_motion::RootMotion>,
        Option<&crate::creature::update_gate::UpdateGate>,
        Option<&crate::world::level::ClipTree>,
    )>,
    mut trace_lines: ResMut<ScriptTrace>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut projectile_sounds: MessageWriter<crate::audio::creature_sound::ProjectileSound>,
    mut arrows_seen: MessageWriter<crate::render::arrows::ArrowSeen>,
    pass: Res<super::world_pass::PassCreature>,
) {
    let now = creature_clock(&world);
    // RequestPath lifts and puts back a mover's stamp in place (`route::request_path`): not a change the grid's other readers
    // are told of, as the stamps' own sync's are not (`creature_stamps::sync`).
    let mut grid = grid.as_mut().map(|g| g.bypass_change_detection());
    let trace = super::script_trace();
    let mut shots = Vec::new();
    let mut arrows = Vec::new();
    let mut motions = Vec::new();
    let mut turn = creatures.iter_many_mut(&pass.entities);
    while let Some(item) = turn.fetch_next() {
        // An entity of the creature that is not of this query (no performer, a stale drawing) is passed by.
        let Ok((
            entity,
            object,
            mut performer,
            mut player,
            mut transitions,
            mut at,
            mut walker,
            mut motion,
            _,
            clip_tree,
        )) = item
        else {
            continue;
        };
        // sf-creatures: the dead do nothing (their death is `die`'s).
        if world.0.creature_dead(object.0) {
            continue;
        }
        // What follows is CCCreature::Update's commands' step (CCObject::StepCommands, its last call, 0x006BE4B0), run at the
        // creature's turn, which the world pass gives it. Its milliseconds are those since its last update (ObjectTimer +8,
        // 0x006FA1D0).
        let update_ms = world.0.update_ms(object.0, time.delta_secs() * 1000.0);
        // In a deathblow's Cast, or an effect's pose: nothing else is done until it ends.
        if performer.blow.is_some() || performer.pose.is_some() {
            continue;
        }
        // Sub-action 12's second step (Talk 0x007A3700): the dialogue event, unless the scripts cleared the command since.
        if let Some((target, file)) = performer.talk_due.take() {
            if world
                .0
                .get(object.0)
                .and_then(|o| o.current.as_ref())
                .is_some_and(|c| c.kind == START_CONVERSATION)
            {
                // RunEventScript at once on the target (0x007A37DA), as the dialogue's own deliveries run it.
                crate::scripting::with_world_functions(&mut world.0, &install.0, &mut cache, talks.as_deref(), |f| {
                    speak_to(f, target, object.0, file)
                });
            }
            continue;
        }
        // S5: an attack under way goes on.
        if performer.attack.is_some() {
            let mut attack = Attacking {
                ground: ground.as_deref(),
                now,
                ms: update_ms,
                grid: grid.as_deref_mut(),
                world: &mut world,
                install: &install.0,
                cache: &mut cache,
                talks: talks.as_deref(),
                trace: &mut trace_lines,
                log: trace,
                shots: &mut shots,
                arrows: &mut arrows,
                motions: &mut motions,
            };
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            attack.carry_out(object.0, &mut body);
            continue;
        }
        // An interact command (type 37) under way: its sync animation stepped; ended by the scripts' clearing it, or by a failure
        // of its walk, the end handler (0x007472E0) still runs (the controller on, the creature on the ground).
        if let Some(st) = performer.interact.as_ref() {
            let ours = world
                .0
                .get(object.0)
                .and_then(|o| o.current.as_ref())
                .is_some_and(|c| c.kind == INTERACT && c.id == st.command);
            if !ours {
                let began = st.playing();
                performer.interact = None;
                interact::finish(&mut world, object.0, &mut at, ground.as_deref(), began);
                performer.moving = false;
                performer.searching = None;
                performer.goal = None;
                walker.stop_movement(true);
                walker.turning = None;
                if world.0.get(object.0).is_some_and(|o| o.current.is_none()) {
                    let pause = performer.pause;
                    transitions.play(&mut player, PAUSE_ROW, pause, BLEND).repeat();
                }
            } else if st.playing() {
                let mut body = Body {
                    performer: &mut performer,
                    player: &mut player,
                    transitions: &mut transitions,
                    at: &at,
                    walker: &mut walker,
                };
                if interact::tick(
                    &mut world,
                    &install.0,
                    object.0,
                    &mut body,
                    now,
                    &mut trace_lines,
                    &mut motions,
                ) {
                    interact::finish(&mut world, object.0, &mut at, ground.as_deref(), true);
                }
                continue;
            } else if !performer.moving && performer.searching.is_none() {
                let partner = performer.interact.as_ref().map(|s| s.partner);
                let goal = partner.and_then(|p| {
                    crate::scripting::with_world_functions(
                        &mut world.0,
                        &install.0,
                        &mut cache,
                        talks.as_deref(),
                        |f| paragon_core::turn_goal(f, object.0, p),
                    )
                });
                interact::after_walk(&mut world, object.0, &mut performer, &mut walker, at.translation, goal);
                continue;
            }
        }
        // A move or a timed command the scripts cleared (ClearAllCommands) stops where it is: its
        // command gone, or an ability begun in its place (use_abilities' to carry out, not this).
        let current = world.0.get(object.0).map(|o| o.current.as_ref().map(|c| c.kind));
        if (performer.moving
            || performer.until.is_some()
            || performer.start_at.is_some()
            || performer.searching.is_some())
            && current.is_some_and(|c| c.is_none_or(|k| k == USE_ABILITY))
        {
            let animating = performer.animation.is_some();
            performer.moving = false;
            performer.until = None;
            performer.animation = None;
            performer.start_at = None;
            performer.searching = None;
            performer.points = None;
            performer.using = None;
            performer.talking = None;
            performer.held = None;
            walker.turning = None;
            performer.goal = None;
            // A move the clear ended drops its walk with no stop clip (`Commands::MoveToLocationEnd` 0x00746D60 and the other
            // move ends, status not success, `CCCreature::DropWalk`; `TurnEnd` 0x00746E10 sets state 0): the core says which ends.
            if world.0.walk_drops.contains(&object.0) {
                walker.drop_walk();
            } else {
                walker.stop_movement(true);
            }
            // An ability in its place plays its own clips (`use_abilities`: its approach's walk or stand, then its conjure or
            // cast), which may have begun this frame already: a pause here would take the cast clip's place (Wynne's Arcane
            // Bolt ordered over her AI's Wait played Cast Direct end 290 and never Cast Direct 246).
            // A cleared PlayAnimation stops no clip (`Commands::PlayAnimationEnd` 0x00746E80): its clip runs out.
            if current == Some(None) && animating {
                let row = transitions.row().unwrap_or(crate::creature::clipset::PAUSE_ROW); // 0x006956B8
                super::performer::let_clip_run_out(
                    &performer,
                    &mut transitions,
                    &player,
                    &InstallData::new(&install.0, None),
                    row,
                );
            } else if current == Some(None) {
                let pause = performer.pause;
                transitions.play(&mut player, PAUSE_ROW, pause, BLEND).repeat();
            }
        }
        // #34: a move whose start a group move put off (0x006ADF70's delay) sets off when it is
        // due, its way found as a retargeted move's is (below), to where its command says then.
        if let Some(due) = performer.start_at {
            if now < due {
                continue;
            }
            performer.start_at = None;
            performer.moving = true;
            performer.goal = Some(at.translation);
            performer.begin_move(&mut walker, &mut player, &mut transitions);
        }
        // A walk to a creature (ApproachRanged 0x007AA200, every run after the first, a search under way or a path walked):
        // the target tested valid, else -7 (ApproachTargetValid 0x007A59C0); the goal chosen again where the target has moved
        // from where the walk was sent (ApproachGoalMoved 0x007A50F0: within 4 m any move, beyond a move past 1.55 m;
        // SetApproachGoal 0x007A6CA0, vectors 1 and 3 the target's place), its search the move update's flag 3, a new one
        // from call 1 even while one is under way (0x007A9240); then the timeout, -10 (ApproachTimedOut 0x007A2210). Before
        // the move update's own tests, as there. A follow is none for a move away (its flag 5 skips the re-goal, 0x007AA4D0).
        if let Some(follow) = performer.follow
            && (performer.moving || performer.searching.is_some())
            && world.0.get(object.0).and_then(|o| o.current.as_ref()).map(|c| c.id) == Some(follow.command)
        {
            let target = world.0.get(follow.target).map(|t| t.position.glam());
            let gone = target.is_none()
                || paragon_core::approach::target_gone(
                    world.0.is_dead(follow.target),
                    follow.allow_dead,
                    world.0.get(follow.target).map(|t| t.area) != world.0.get(object.0).map(|o| o.area),
                    follow.target == object.0,
                    0.0,
                );
            if gone {
                performer.approach_timer = None;
                performer.moving = false;
                performer.goal = None;
                performer.band = None;
                performer.talking = None;
                performer.follow = None;
                performer.searching = None;
                walker.drop_walk(); // the move's end drops the walk (MoveToLocationEnd 0x00746D60)
                world.0.complete(object.0, paragon_core::TARGET_DESTROYED);
                let pause = performer.pause;
                transitions.play(&mut player, PAUSE_ROW, pause, BLEND).repeat();
                trace_lines.push(format!("{now:.2} s: object {} loses its target", object.0));
                continue;
            }
            // A walk waiting for a creature in its way searches nothing (the move update answers at its head in state 4,
            // 0x007A9190); its re-goal is taken when the wait is out.
            let stop_left = super::approach::stop_left(
                &install.0,
                &world.0,
                object.0,
                None,
                &walker,
                Some(&performer),
                Some(&player),
            );
            if let Some(there) = target
                && !matches!(performer.blocked, paragon_core::in_way::Blocked::Waiting(_))
                && paragon_core::approach::goal_moved(
                    Some(follow.seen.core()),
                    at.translation.truncate().core(),
                    there.truncate().core(),
                    stop_left,
                )
            {
                // The timeout is tested on the re-goal's run too: a target that keeps moving re-goals every update
                // (ApproachTimedOut 0x007A2210).
                let p = &mut *performer;
                let searched = p.searching.as_mut().and_then(|s| s.then.timer_mut());
                if searched.or(p.approach_timer.as_mut()).is_some_and(|a| a.timed_out()) {
                    performer.approach_timer = None;
                    performer.moving = false;
                    performer.goal = None;
                    performer.searching = None;
                    walker.drop_walk(); // the move's end drops the walk (MoveToLocationEnd 0x00746D60)
                    world.0.complete(object.0, TIMEOUT);
                    let pause = performer.pause;
                    transitions.play(&mut player, PAUSE_ROW, pause, BLEND).repeat();
                    trace_lines.push(format!("{now:.2} s: object {} times out", object.0));
                    continue;
                }
                performer.follow = Some(move_update::Follow {
                    seen: there.truncate(),
                    ..follow
                });
                // A walk under way re-goals in place; a first search not yet answered starts again with what it was for
                // (the first run's own work, the auto modes and the goal chooser, run again on its call 1).
                let (range, then) = match performer.searching.take() {
                    Some(search) if !performer.moving && search.command == follow.command => {
                        (search.range, search.then)
                    }
                    _ => (follow.range, Then::Regoal),
                };
                performer.searching = Some(Searching {
                    command: follow.command,
                    goal: there,
                    range,
                    calls: 0,
                    then,
                });
            }
        }
        // A walk whose path search answered 4 on its last call asks again (the move update 0x007A9130 calls RequestPath
        // once an update, the search keeping its ends): neither walking nor counting the standing until it answers
        // ([`step_search`]). A door opened meanwhile (the use before it, whose USE the door's script answers at the next
        // update's event pass) is open to it (#259, #263).
        if performer.searching.is_some() {
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            step_search(
                &mut world,
                &install.0,
                &mut cache,
                talks.as_deref(),
                grid.as_deref_mut(),
                object.0,
                &mut body,
            );
            continue;
        }
        // #34: a move to a location retargeted in place (the party follow's each 0.5 s, a click's
        // on a move under way): the same command, its way found again from where it is, run or
        // walked as it now says; none found, it fails as a move with no way does.
        // A walker waiting for a creature in its way takes no new goal until the wait is out: the move update answers 0 at
        // its head in state 4, flag 3 or not (0x007A9190).
        if performer.moving
            && !matches!(performer.blocked, paragon_core::in_way::Blocked::Waiting(_))
            && performer.goal.is_some()
            && let Some(to) = world.0.get(object.0).and_then(|o| {
                o.current
                    .as_ref()
                    .filter(|c| c.kind == MOVE_TO_LOCATION && c.flag(paragon_core::FLAG_REGOAL))
                    .and_then(|c| c.location)
            })
        {
            let to = to.position.glam();
            // The request clears flag 3 (0x007A9307).
            if let Some(c) = world.0.get_mut(object.0).and_then(|o| o.current.as_mut()) {
                c.set_flag(paragon_core::FLAG_REGOAL, false);
            }
            performer.goal = Some(to);
            performer.approach_timer = None;
            // Run or walk is decided again on the new path (`step_search`'s Move, #277).
            let id = world.0.get(object.0).and_then(|o| o.current.as_ref()).map(|c| c.id);
            // The follow writes the move's vectors 0 and 1 and its flags 3, 1 and 6 itself (DAOLib dev/PARTY.md:226, "What
            // the move does with it"), and the move update on flag 3 stops the walker (0x006A9430, its walker data zeroed,
            // the movement state not set to stopping: 0x00A63AC0), frees its search (MovementPath's Free 0x00A625B0;
            // 0x00A62890 puts a new empty path object at MovementPath +0x14) and asks RequestPath afresh (0x007A9240): a new
            // search, call 1 in this update. Its straight walk (Direct, before the driver) answers 1 at once, so a
            // re-follow over open ground walks on now; a search whose answer is not due (the setup's 4, DAOLib
            // dev/PATHFINDING.md "Every walk's search, its answers and a retarget") holds it 1 or 2 updates
            // ([`step_search`]). Meanwhile the walker goes on to the waypoint it was walking to, its movement state kept
            // (`HoldAtWaypoint` 0x00A62BC0 before the free, `FinishDirectPath` 0x00A62C30 on the fresh call's 4).
            performer.searching = id.map(|command| Searching {
                command,
                goal: to,
                range: (0.0, 0.0),
                calls: 0,
                then: Then::Move {
                    location: true,
                    retarget: true,
                    asked: to,
                },
            });
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            step_search(
                &mut world,
                &install.0,
                &mut cache,
                talks.as_deref(),
                grid.as_deref_mut(),
                object.0,
                &mut body,
            );
            continue;
        }
        // Out of a move, no standing is counted: the next move's count starts from nothing.
        if !performer.moving {
            performer.stall = paragon_core::Stall::default();
            performer.follow = None;
        }
        // A move is done when its path is walked and the creature has stopped.
        if performer.moving {
            if performer.approach_timer.as_mut().is_some_and(|a| a.timed_out()) {
                performer.approach_timer = None;
                performer.moving = false;
                performer.goal = None;
                walker.drop_walk(); // the move's end drops the walk (MoveToLocationEnd 0x00746D60)
                world.0.complete(object.0, TIMEOUT);
                let pause = performer.pause;
                transitions.play(&mut player, PAUSE_ROW, pause, BLEND).repeat();
                trace_lines.push(format!("{now:.2} s: object {} times out", object.0));
                continue;
            }
            // A creature in the way (the move update 0x007A9130, read 2026-10-25, checked by lib-agent-2 in DAOLib 1e13674:
            // `paragon_core::in_way`). Waiting (state 4), the update answers 0x007A3190(creature, 0) at its head
            // (0x007A9190): nothing walks, no standing is counted, no arrival. Not ported: 0x007A3B90 (0x007A961A), which in a conversation (mode 4) holds a walker about
            // to step into the dialogue's rectangle in state 4 with the timer 0x7FFFFFFF.
            // The move update's answer 0 (going on) is -8 where hold position blocks the creature (FilterMoveResult 0x007A3190
            // at 0x007A9190, 0x007A96B5 and 0x007A9894; `paragon_core::filter_move_result`): the move ends as a stall's does.
            macro_rules! hold_fails {
                () => {
                    if paragon_core::filter_move_result(
                        &world.0,
                        Some(&InstallData::new(&install.0, None)),
                        object.0,
                        0,
                    ) == paragon_core::DISABLED
                    {
                        performer.approach_timer = None;
                        performer.moving = false;
                        performer.goal = None;
                        performer.band = None;
                        performer.using = None;
                        performer.talking = None;
                        walker.drop_walk(); // the move's end drops the walk (MoveToLocationEnd 0x00746D60)
                        world.0.complete(object.0, paragon_core::DISABLED);
                        let pause = performer.pause;
                        transitions
                            .play(&mut player, PAUSE_ROW, pause, BLEND)
                            .repeat();
                        trace_lines.push(format!(
                            "{now:.2} s: object {} is held in position",
                            object.0
                        ));
                        continue;
                    }
                };
            }
            // A walk through places runs its own move update (`multi_move`), the waiting and the re-path in it: its sub-action
            // goes on past them (0x007A9BD0 searches ahead while the update answers 0).
            if performer.points.is_none() && matches!(performer.blocked, paragon_core::in_way::Blocked::Waiting(_)) {
                hold_fails!();
                continue;
            }
            // State 2: its way searched afresh to the same goal (0x007A9190 forces flag 3; 0x007A9240), the standing
            // count kept (0x007A9250 resets it only for another state).
            if performer.points.is_none()
                && performer.blocked == paragon_core::in_way::Blocked::Repath
                && let Some(goal) = performer.held.take().or_else(|| walker.path.last().copied().glam())
                && let Some(command) = world.0.get(object.0).and_then(|o| o.current.as_ref()).map(|c| c.id)
            {
                trace_lines.push(format!("{now:.2} s: object {} searches its way again", object.0));
                performer.searching = Some(Searching {
                    command,
                    goal,
                    range: (0.0, 0.0),
                    calls: 0,
                    then: Then::Repath,
                });
                let mut body = Body {
                    performer: &mut performer,
                    player: &mut player,
                    transitions: &mut transitions,
                    at: &at,
                    walker: &mut walker,
                };
                step_search(
                    &mut world,
                    &install.0,
                    &mut cache,
                    talks.as_deref(),
                    grid.as_deref_mut(),
                    object.0,
                    &mut body,
                );
                continue;
            }
            // A path the search is still making longer takes this update's call of RequestPath (flag 4, the move update's
            // search block after its waiting and re-path tests and before its walk part, 0x007A9240-0x007A93D5); a 4 or a
            // failure returns before the walk part.
            if performer.points.is_none() && performer.growing.is_some() {
                let mut body = Body {
                    performer: &mut performer,
                    player: &mut player,
                    transitions: &mut transitions,
                    at: &at,
                    walker: &mut walker,
                };
                if super::route::grow_path(&mut world, &install.0, grid.as_deref_mut(), object.0, &mut body) {
                    continue;
                }
            }
            let mut met_controlled = false;
            // The walk part's look at who is in its way (0x007A95DF: out of combat 0x007A3810, then 0x007A3A20 on 1; in
            // combat 0x007A8FF0), from the walker's place toward its next waypoint. A follow move (flag 12) the controlled
            // creature blocks is stopped and done (0x006A9430(1), the move update's 1): its path dropped, it ends below as
            // an arrival does, once stopped.
            if let Some(next) = walker.path.get(walker.next).copied() {
                let follow = world
                    .0
                    .get(object.0)
                    .and_then(|o| o.current.as_ref())
                    .is_some_and(|c| c.flag(paragon_core::in_way::FLAG_FOLLOW));
                let in_combat = paragon_core::approach::is_in_combat(&world.0, object.0);
                let data = InstallData::new(&install.0, None);
                let mut f = paragon_core::Functions::new(&mut world.0);
                f.data = Some(&data);
                let verdict = paragon_core::in_way::step(
                    &mut f,
                    object.0,
                    at.translation.core(),
                    next - at.translation.core(),
                    follow,
                    in_combat,
                    &mut performer.blocked,
                    &|w, o| paragon_core::approach::is_in_combat(w, o),
                    // The rooms' visibility (the candidates' room mask, as perception's; every room without a ground).
                    &|w, a, b| ground.as_deref().is_none_or(|g| g.views(w, a, b)),
                );
                match verdict {
                    paragon_core::in_way::Verdict::Done => {
                        walker.stop_movement(true);
                        performer.band = None;
                        met_controlled = true;
                        trace_lines.push(format!("{now:.2} s: object {} met the controlled creature", object.0));
                    }
                    paragon_core::in_way::Verdict::Blocked => {
                        trace_lines.push(format!(
                            "{now:.2} s: object {} blocked: {:?}",
                            object.0, performer.blocked
                        ));
                    }
                    _ => {}
                }
                // The move update's walk part takes the attack target as the move target where it is within the approach range
                // of the move's goal (0x007A9430: `IsWithinCombatApproachRange` with the goal, the facing not checked), else
                // clears it; a creature with the strafe clips only.
                if walker.strafe.is_some() {
                    let goal = walker.path.last().copied().unwrap_or(at.translation.core());
                    walker.move_target = paragon_core::strafe::within_approach_range(
                        &f,
                        object.0,
                        goal,
                        false,
                        walker.move_target.is_some(),
                    );
                }
            }
            // The move update's walk part then keeps the walker out of a conversation's space (`KeepWalkerOutOfConversation`
            // 0x007A3B90, called at 0x007A961A after the in-the-way reaction): in the dialogue mode only, a walker outside the box
            // whose point two personal spaces ahead (`CCCreature::PersonalSpace` 0x006A21A0, slot 0x9C) is inside it is held, state
            // 4 with a timer of 0x7FFFFFFF, and listed for the mode's leave.
            if world.0.interface.game_mode == paragon_core::GameMode::Dialog && walker.path.get(walker.next).is_some() {
                let appearance = world.0.get(object.0).map_or(0, |o| o.appearance);
                let data = InstallData::new(&install.0, None);
                let space = paragon_core::per_space_of(Some(&data), appearance);
                let forward = at.rotation * Vec3::Y;
                if world.0.keep_out.keep_walker_out_of_conversation(
                    true,
                    Some(performer.blocked.state()),
                    object.0,
                    Vec2::new(at.translation.x, at.translation.y).core(),
                    Vec2::new(forward.x, forward.y).core(),
                    space,
                ) {
                    performer.blocked.keep();
                }
            }
            // A walk through places: its run (0x007A9BD0) after the in-the-way pass, its move update's band and standing count
            // its own; ended by its answer. The sub-action runs in its creature's update, which the world's time slice
            // paces (`ai_slice`, World_Update 0x0064B010): it runs at the creature's turn, its search included.
            if performer.points.is_some() {
                let mut body = Body {
                    performer: &mut performer,
                    player: &mut player,
                    transitions: &mut transitions,
                    at: &at,
                    walker: &mut walker,
                };
                let answer = multi_move::step(
                    &mut world,
                    &install.0,
                    &mut cache,
                    talks.as_deref(),
                    grid.as_deref_mut(),
                    object.0,
                    &mut body,
                    time.delta_secs() * 1000.0,
                    met_controlled,
                );
                if let Some(answer) = answer {
                    if answer != 0 {
                        multi_move::end(&mut world, object.0, &mut body, answer);
                        trace_lines.push(format!(
                            "{now:.2} s: object {} ends its walk through places: {answer}",
                            object.0
                        ));
                    }
                    continue;
                }
            }
            // A walk with a band ends in the band and nowhere else (the move update 0x007A9130, after the controller's update
            // each frame: WithinBand(position, vector 1, float 2, 0) at 0x007A964C, then StopMovement(true) and the answer 1,
            // 0x007A9770): not on the path's end, not on the speed. Slot 33's arrival of a use (0x0074D0A0) answers 1 before
            // the update on the later runs of ApproachMelee, for a placeable that is no door (0x007AA893). A walk with no
            // band (a turn) ends with its path, as before.
            let here = at.translation.truncate();
            let in_band = performer.band.is_some_and(|b| b.holds(here))
                || performer
                    .using
                    .is_some_and(|u| move_update::use_arrived(&world, u.target, at.translation, u.spot));
            if in_band {
                walker.stop_movement(true);
            }
            if !in_band && !met_controlled {
                // Standing too long fails the move with -4 (#72): sub-action 14, a move to a location (0x007A99B0), ends in
                // the move update 0x007A9130, whose counter fails a walker that has stood under 2 cm for 1 s of updates under
                // 300 ms (2 s out of combat) (DAOLib dev/TURN_BASED.md, `Stall`); a use's walk is ApproachMelee's, the same
                // update. A move to an object's update counts the same way: the command adds sub-action 4 for a placeable or 15
                // for another object (`MoveToObjectStart` 0x00746F00), and the approaches that run them (`ApproachMelee`
                // 0x007AA560 at 0x007AA7CC, `ApproachRanged` 0x007AA200 at 0x007AA546) and a move to several places
                // (sub-action 52, 0x007A9BD0) call 0x007A9130 with the parameter 7, as `MoveToLocation` does (0x007A9BB9).
                if (performer.band.is_some() || walker.next < walker.path.len())
                    && performer.stall.stood(
                        at.translation.truncate().core(),
                        update_ms,
                        paragon_core::approach::quick_stall(&world.0, object.0),
                        paragon_core::ai_level(&world.0, object.0),
                    )
                {
                    performer.approach_timer = None;
                    performer.moving = false;
                    performer.goal = None;
                    // Slot 33's arrival is tested above, each update, so a use held short of its spot (the Fade's jump portals)
                    // has arrived before this.
                    performer.band = None;
                    performer.using = None;
                    performer.talking = None;
                    walker.drop_walk(); // the move's end drops the walk (MoveToLocationEnd 0x00746D60)
                    world.0.complete(object.0, -4);
                    let pause = performer.pause;
                    transitions.play(&mut player, PAUSE_ROW, pause, BLEND).repeat();
                    trace_lines.push(format!("{now:.2} s: object {} stood too long", object.0));
                    continue;
                }
                // A turn in flight (sub-actions 40 and 42, `TurnToward` 0x007A51F0) is run again each run: within a degree it is
                // done (0x007A53F8: the controller's turn stopped), over it a creature whose effects' bit 2 is set fails -8
                // (0x007A5301), else it steps again.
                if let Some(target) = walker.turning
                    && walker.next >= walker.path.len()
                    && performer.band.is_none()
                {
                    match turn_run(
                        &mut world,
                        &install.0,
                        &mut cache,
                        talks.as_deref(),
                        object.0,
                        walker.orientation,
                        target,
                    ) {
                        paragon_core::TurnRun::Done => walker.turning = None,
                        paragon_core::TurnRun::Disabled => {
                            performer.moving = false;
                            performer.talking = None;
                            walker.drop_walk();
                            world.0.complete(object.0, paragon_core::TURN_DISABLED);
                            trace_lines.push(format!("{now:.2} s: object {}'s turn is disabled", object.0));
                            continue;
                        }
                        paragon_core::TurnRun::Turning => {}
                    }
                }
                if let Some(target) = walker.turning {
                    walker.turn_toward_update(paragon_core::drawn(&world.0, object.0), target, update_ms as i32);
                }
                if performer.band.is_some()
                    || walker.next < walker.path.len()
                    || walker.speed > 0.01
                    || walker.turning.is_some()
                {
                    hold_fails!();
                    continue;
                }
            }
            performer.approach_timer = None;
            performer.moving = false;
            performer.goal = None;
            performer.band = None;
            // A use's walk ended: ApproachMelee (0x007AA560) is done only on arrival (the spot within 0.05 m, or slot 33's
            // test, 0x0074D0A0: within 1.0 of the placeable's centre, or no farther from it than the spot is); a walk
            // that stops short (a path to the nearest point of an unreachable place: the answer 1 with a path that
            // stops short, DAOLib dev/PATHFINDING.md section 8) leaves the user standing, and the move update's stuck
            // counter ends the command with -4, INVALID_PATH (dev/PLACEABLES.md (c); dev/TURN_BASED.md "When the approach
            // would not arrive"), with no use sent. The counter's 1 s of standing is not waited out here.
            let status = SUCCESSFUL;
            if let Some(using) = performer.using.take()
                && using.uses
            {
                // Arrived: the band holds or slot 33 answered (above); the path's end outside both is the stall's -4. A move to
                // the placeable ends here; a use's sub-action 21 follows.
                use_placeable(
                    &mut world,
                    &install.0,
                    &mut cache,
                    talks.as_deref(),
                    using.target,
                    object.0,
                );
            }
            if let Some((target, file)) = performer.talking.take() {
                match performer.talk_face.take() {
                    // Sub-action 40 after the walk to the spot (0x007452A0): TurnToPoint (0x007A6AF0) turns toward the
                    // target's place, `TurnToward` (0x007A51F0) on the normalised way to it, and the talk follows the turn.
                    Some(point) => {
                        let facing = (point - at.translation).core();
                        // Its first run (`TurnToward` 0x007A51F0, `turn_run`): done within a degree, -8 over it disabled.
                        match turn_run(
                            &mut world,
                            &install.0,
                            &mut cache,
                            talks.as_deref(),
                            object.0,
                            walker.orientation,
                            facing,
                        ) {
                            paragon_core::TurnRun::Disabled => {
                                world.0.complete(object.0, paragon_core::TURN_DISABLED);
                                continue;
                            }
                            // Faced already: the talk follows at once, as with no turn.
                            paragon_core::TurnRun::Done => {
                                begin_talk(&mut world.0, &mut performer, target, object.0, file);
                            }
                            paragon_core::TurnRun::Turning => {
                                performer.talking = Some((target, file));
                                performer.moving = true;
                                walker.running = false;
                                walker.turning = Some(facing);
                                walker.turn_toward_update(
                                    paragon_core::drawn(&world.0, object.0),
                                    facing,
                                    update_ms as i32,
                                );
                                continue;
                            }
                        }
                    }
                    None => begin_talk(&mut world.0, &mut performer, target, object.0, file),
                }
            }
            // MoveToLocation is 36, 14, then 42 (0x00745630): the move done, the creature turns to the location's orientation
            // (TurnToward 0x007A51F0, done within 1 degree) and the command ends after the turn, not with the move. A walk
            // with no band (the turn itself) ends as before; a zero orientation, a click's or a follow's, turns not at all.
            if !performer.turned
                && performer.interact.is_none()
                && let Some(location) = world
                    .0
                    .get(object.0)
                    .and_then(|o| o.current.as_ref())
                    .filter(|c| c.kind == MOVE_TO_LOCATION)
                    .and_then(|c| c.location)
                    .and_then(|l| l.turn())
            {
                performer.turned = true;
                // Sub-action 42's first run (`TurnToward` 0x007A51F0, `turn_run`): -8 over a degree disabled; done within one,
                // the command then ending with the walk as a turn that is over does.
                match turn_run(
                    &mut world,
                    &install.0,
                    &mut cache,
                    talks.as_deref(),
                    object.0,
                    walker.orientation,
                    location,
                ) {
                    paragon_core::TurnRun::Disabled => {
                        world.0.complete(object.0, paragon_core::TURN_DISABLED);
                        continue;
                    }
                    paragon_core::TurnRun::Done => {}
                    paragon_core::TurnRun::Turning => {
                        walker.turning = Some(location);
                        walker.turn_toward_update(paragon_core::drawn(&world.0, object.0), location, update_ms as i32);
                    }
                }
                performer.moving = true;
                walker.running = false;
                continue;
            }
            // An interaction's walk or turn done goes on to its next step (`interact::after_walk`), the command not ended.
            if performer.interact.is_none() {
                world.0.complete(object.0, status);
            }
            trace_lines.push(format!("{now:.2} s: object {} arrives", object.0));
            if trace {
                info!("{now:.2} s: object {} arrives", object.0);
            }
            // A walk stops dead, the pause fading in (the anim controller's stop with no clip goes to its idle,
            // `EndTransition` 0x00A6BF70); a run's stop clip (movement/walk.rs) hands back to the pause itself.
            if walker.held.is_none()
                && let Some(pause) = transitions.enter_idle(&mut player, performer.pause, MOVE_BLEND)
            {
                pause.repeat(); // `EnterIdle` 0x00A6ABF0: the pause over the movement tree (0x00A6AC81)
            }
            // Its command goes on, not to begin again: `interact::after_walk` takes it from here at the next step.
            if performer.interact.is_some() {
                continue;
            }
        }
        if let Some(until) = performer.until {
            if now < until {
                continue;
            }
            performer.until = None;
            if performer.animation.is_some() {
                let mut body = Body {
                    performer: &mut performer,
                    player: &mut player,
                    transitions: &mut transitions,
                    at: &at,
                    walker: &mut walker,
                };
                let ended = step_animation(
                    &mut world.0,
                    &install.0,
                    object.0,
                    &mut body,
                    now,
                    &mut trace_lines,
                    trace,
                );
                if !ended {
                    continue;
                }
            } else if let Some(command) = performer.deferred.take() {
                sheathing(
                    &mut world.0,
                    &mut performer,
                    &mut player,
                    &mut transitions,
                    object.0,
                    &command,
                    now,
                    true,
                );
                continue;
            } else {
                // A flight's sub-action 37 answers 1 at its step's end with no play call (0x007A4390, its int 4 0 and flag 4
                // unset): the clip goes on to what its clip set hands it to, no pause asked.
                let flight = world
                    .0
                    .get(object.0)
                    .and_then(|o| o.current.as_ref())
                    .is_some_and(|c| c.kind == FLY);
                world.0.complete(object.0, SUCCESSFUL);
                trace_lines.push(format!("{now:.2} s: object {} completes its command", object.0));
                if trace {
                    info!("{now:.2} s: object {} completes its command", object.0);
                }
                if !flight {
                    let pause = performer.pause;
                    transitions.play(&mut player, PAUSE_ROW, pause, BLEND).repeat();
                }
            }
        }
        // A command a load put back as under way resumes from its saved sub-actions: the engine's restore calls no start
        // handler (0x00747100; DAOLib dev/SAVES.md :92).
        let resumed = world
            .0
            .get_mut(object.0)
            .filter(|o| o.current.is_some())
            .and_then(|o| o.resumed.take());
        // A 32 already under way is its sub-action 51's (0x007AAC10), which `effect_poses` carries out, and was begun once
        // (by `start_execute_effect` or below). It is not begun again each frame: one whose effect shows no pose here (a
        // SimulateDeath, which `die` draws; any effect with no clip) came this far every frame, and its "begins command
        // 32" filled the trace every 0.05 s (#240).
        if executing_effect(&world.0, object.0) {
            continue;
        }
        let next = world.0.start_next(object.0).cloned();
        // The command that ended is ended before the next begins (`StepCommands` 0x0073D320: `EndShared` 0x00746900, then
        // `StartNextCommand`): its stop reaches the walker before the next command's walk gives it a path.
        crate::movement::command_end::apply_ends_of(&mut world.0, object.0, &mut walker, motion.as_deref_mut());
        let Some(mut command) = next else {
            continue;
        };
        // The keys' drive (command 0x21, `Commands::DriveStart` 0x00745870) is carried out by movement/steer.rs each frame
        // (`CSSubActionHandler::Drive` 0x007A8C20, paragon_core::drive), not begun here.
        if command.kind == paragon_core::drive::DRIVE {
            continue;
        }
        let mut resumed_animation = None;
        let mut resumed_mode = None;
        if let Some(subs) = resumed {
            match resume_of(&command, &subs) {
                Resume::Timed(seconds) => {
                    performer.until = Some(now + seconds);
                    trace_lines.push(format!(
                        "{now:.2} s: object {} resumes its wait, {seconds:.2} s left",
                        object.0
                    ));
                    continue;
                }
                Resume::Animation {
                    animation,
                    phase,
                    saved,
                } => resumed_animation = Some((animation, phase, saved)),
                Resume::Waypoint { index, mode } => {
                    if let Some(first) = command.ints.get_mut(1) {
                        *first = index;
                    }
                    resumed_mode = Some(mode);
                }
                // Set up again, or run from its top: the handler's own first step (moves and turns re-path from where
                // the creature stands, a one-tick step runs whole).
                Resume::Begin => {}
            }
        }
        // #34, #277: run or walked is decided as each walk's path comes (`runs`); until then it walks.
        walker.running = false;
        performer.band = None;
        performer.turned = false;
        // S5: a use-ability command is carried out by `use_abilities`, from the next frame.
        if command.kind == USE_ABILITY {
            continue;
        }
        trace_lines.push(format!(
            "{now:.2} s: object {} begins command {} {:?} {:?}",
            object.0, command.kind, command.ints, command.floats
        ));
        if trace {
            info!(
                "{now:.2} s: object {} begins command {} {:?} {:?}",
                object.0, command.kind, command.ints, command.floats
            );
        }
        // ExecuteEffect (32): its start (0x00742B70) adds sub-action 51 (`CSSubActionHandler::ExecuteEffect` 0x007AAC10),
        // which `effect_poses` carries out and ends.
        if command.kind == paragon_core::EXECUTE_EFFECT {
            continue;
        }
        // S5: an attack, begun here and carried out each frame by `Attacking::carry_out`.
        if command.kind == ATTACK {
            // The draw is the attack's own: the approach's overlay on the move, else AttackPrepare's standing draw before the
            // turn (`Attacking::carry_out`, 0x007A4F90).
            let target = command.objects.first().copied().unwrap_or(paragon_core::OBJECT_INVALID);
            // `Commands::AttackStart` (0x00742FD0, `paragon_core::swing::attack_start`): a target id naming no object adds no
            // sub-action, and the command, with none to run, ends with success at its next step; a dead one fails in its
            // approach (-7). The approach's kind and range are chosen here, once.
            let Some(start) = with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                paragon_core::swing::attack_start(f, object.0, target, &command, now)
            }) else {
                world.0.complete(object.0, SUCCESSFUL);
                continue;
            };
            performer.attack = Some(start);
            let mut attack = Attacking {
                ground: ground.as_deref(),
                now,
                ms: update_ms,
                grid: grid.as_deref_mut(),
                world: &mut world,
                install: &install.0,
                cache: &mut cache,
                talks: talks.as_deref(),
                trace: &mut trace_lines,
                log: trace,
                shots: &mut shots,
                arrows: &mut arrows,
                motions: &mut motions,
            };
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            attack.carry_out(object.0, &mut body);
            continue;
        }
        // A conversation, as CommandStartConversation's start does it (`carry_out::talk_approach`, 0x007452A0): the speaker
        // walks within reach of a target with no interaction radius (sub-action 15, reach max(3, PerSpace + 1)), or to the
        // spot before one that has a radius, if it is farther than that spot (sub-action 14, float 0 its PerSpace), else
        // stays; then EVENT_TYPE_DIALOGUE (18) is run on the target's script, its creator the speaker and resource 0 the
        // dialog named (rules_core's UT_Talk begins it). After a walk to a spot the speaker first turns to face the target
        // (sub-action 40: `talk_face`, taken at the walk's end).
        if command.kind == START_CONVERSATION {
            let target = command.objects.first().copied().unwrap_or(paragon_core::OBJECT_INVALID);
            let file = command.strings.first().cloned().unwrap_or_default();
            let Some((there, radius, facing)) = world.0.get(target).map(|o| {
                let way = paragon_core::doors::facing_direction(o.facing());
                (o.position.glam(), o.interaction_radius, way.extend(0.0))
            }) else {
                // The exe faults on a missing target (no check at 0x00745355).
                world.0.complete(object.0, FAILED);
                continue;
            };
            let personal_space = with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                paragon_core::per_space(f, object.0)
            });
            let here = at.translation;
            performer.talk_face = None;
            let (goal, range, follow) =
                match carry_out::talk_approach(radius, personal_space, there.core(), facing, here.core()) {
                    carry_out::TalkApproach::Follow { reach } => {
                        if carry_out::within_talk_reach(here.truncate().core(), there.truncate().core(), reach) {
                            begin_talk(&mut world.0, &mut performer, target, object.0, file);
                            continue;
                        }
                        (there, (reach, 0.0), true)
                    }
                    carry_out::TalkApproach::ToSpot { spot, range, face } => {
                        performer.talk_face = Some(face.glam());
                        (spot.glam(), (range, 0.0), false)
                    }
                    carry_out::TalkApproach::Here => {
                        begin_talk(&mut world.0, &mut performer, target, object.0, file);
                        continue;
                    }
                };
            // The walk runs the move update 0x007A9130 from its first run (0x007AA200, 0x007A99B0): its search answers as a
            // move's ([`step_search`]), a door's 6 failing the command with -9 for the scripts to open the door.
            performer.follow = follow.then_some(move_update::Follow {
                command: command.id,
                target,
                seen: there.truncate(),
                range,
                allow_dead: command.flag(13),
            });
            performer.searching = Some(Searching {
                command: command.id,
                goal,
                range,
                calls: 0,
                then: Then::Talk { target, file },
            });
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            step_search(
                &mut world,
                &install.0,
                &mut cache,
                talks.as_deref(),
                grid.as_deref_mut(),
                object.0,
                &mut body,
            );
            continue;
        }
        // The interact command (type 37, 0x00743690): see `interact`. The walk to the spot or the partner is sub-action 14 or 15's
        // (the move update's search, [`step_search`]), then the turn, then the animation.
        if command.kind == INTERACT {
            match interact::begin(&world.0, &install.0, object.0, &command) {
                Err(status) => world.0.complete(object.0, status),
                Ok((st, walk)) => {
                    let playing = st.playing();
                    performer.interact = Some(st);
                    if let Some(walk) = walk {
                        performer.searching = Some(Searching {
                            command: command.id,
                            goal: walk.goal,
                            range: (paragon_core::interact::REPOSITION_RANGE, 0.0),
                            calls: 0,
                            then: Then::Interact,
                        });
                        let mut body = Body {
                            performer: &mut performer,
                            player: &mut player,
                            transitions: &mut transitions,
                            at: &at,
                            walker: &mut walker,
                        };
                        step_search(
                            &mut world,
                            &install.0,
                            &mut cache,
                            talks.as_deref(),
                            grid.as_deref_mut(),
                            object.0,
                            &mut body,
                        );
                    } else if playing {
                        interact::switch_off(&mut world, object.0);
                    }
                }
            }
            continue;
        }
        // A turn to a facing (the game's degrees, as GetFacing gives them): turned toward at the
        // mover's rate (sub-action 42, TurnToward: commands.md; `Commands::TurnStart` 0x00742200 adds sub-action 42 with the
        // command's data), done once faced. Its end (`Commands::TurnEnd` 0x00746E10) zeroes the controller's desired facing and
        // sets its state 0 before the shared end: the walker's own stop when the turn is done.
        if command.kind == TURN {
            // CommandTurn's angle is a script facing (0x0066E9D0 builds (-sin a, -cos a)): the walker's is the engine's.
            let target = carry_out::turn_to(&command);
            // Sub-action 42's first run (`TurnToward` 0x007A51F0, `turn_run`): done within a degree, -8 over it disabled.
            match turn_run(
                &mut world,
                &install.0,
                &mut cache,
                talks.as_deref(),
                object.0,
                walker.orientation,
                target,
            ) {
                paragon_core::TurnRun::Disabled => {
                    world.0.complete(object.0, paragon_core::TURN_DISABLED);
                    continue;
                }
                paragon_core::TurnRun::Done => {}
                paragon_core::TurnRun::Turning => {
                    walker.turning = Some(target);
                    walker.turn_toward_update(paragon_core::drawn(&world.0, object.0), target, update_ms as i32);
                }
            }
            performer.moving = true;
            // The standing turn, its clip over 30 degrees out of combat, is the movement controller's (state 4:
            // movement/walk.rs); the command is done once faced.
            walker.running = false;
            continue;
        }
        // Sheathing (`Commands::SheathingStart` 0x007429F0: a wait, sub-action 36, then sub-action 48; commands.md): see
        // `sheathing`.
        if command.kind == SHEATHING {
            sheathing(
                &mut world.0,
                &mut performer,
                &mut player,
                &mut transitions,
                object.0,
                &command,
                now,
                false,
            );
            continue;
        }
        // A weapon switch (`Commands::SwitchWeaponSetsStart` 0x00743570: sub-action 22, ForScript_SwitchWeaponSet, then
        // sub-action 48 with 1 when the weapons are drawn): the set made active, the drawn state kept. The new set's models are
        // drawn on the creature by the figure's redraw for what its hands hold (world/level.rs: `redraw_worn`'s `DrawnHands`,
        // `redraw_hero` for the hero), as `OnItemEquipped` rebuilds the model (0x006C16E0).
        if command.kind == SWITCH_WEAPON_SETS {
            // 0x007435A6: the object's creature cast (slot 0x10) null, the start answers 0 and adds no sub-action: anything but a
            // creature does nothing and the command ends in success with no sub-action to run (`CCObject::StepCommands` 0x0073D320).
            let is_creature = world
                .0
                .get(object.0)
                .is_some_and(|o| o.kind == paragon_core::ObjectType::Creature);
            if is_creature {
                let set = command.ints.first().copied().unwrap_or(-1);
                with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                    paragon_core::switch_weapon_set(f, object.0, set);
                });
            }
            world.0.complete(object.0, SUCCESSFUL);
            continue;
        }
        // A flight (`Commands::FlyStart` 0x00742C30: sub-action 47, commands.md). Its sub-action (`CSSubActionHandler::Fly`
        // 0x007A2B60, `paragon_core::carry_out::fly_at`) fails a place further than 30 m on the ground, or one with no straight
        // way where the command's flag 0 is clear (-4); at the place and facing it it is done. Otherwise it switches the
        // controller collision off at once where the chosen clip has no event 0x23 (0x007A2F86) and adds sub-action 37 of the
        // clip (0x007A3053), which the command then runs ([`fly_clip_played`]). `Commands::FlyEnd` (0x00747330) switches the
        // collision back on however the command ends (core's `command_completed`).
        if command.kind == FLY {
            // 0x00742C60: a non-creature owner (slot 0x10's cast null) answers 0, adds no sub-action and is not moved.
            let is_creature = world
                .0
                .get(object.0)
                .is_some_and(|o| o.kind == paragon_core::ObjectType::Creature);
            let mut answer = SUCCESSFUL;
            if let (true, Some(l)) = (is_creature, command.location) {
                let mover = super::route::mover_of(&install.0, &world.0, object.0);
                // `CCCreature::PersonalSpace` (0x006A21A0, slot 0x9C), within which the turn clips by angle are asked.
                let personal_space = with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                    paragon_core::per_space(f, object.0)
                });
                let walks = |from: paragon_core::math::Vec3, to: paragon_core::math::Vec3| {
                    // `CanWalkStraight` (0x00A46710) with flags 1 and 1 (PUSH 1, PUSH 1 at 0x007A2D40): the creature stamps and the
                    // placeable counter not minded. No grid: nothing stands in the way.
                    grid.as_deref().is_none_or(|g| {
                        g.0.direct_flagged(
                            Vec2::new(from.x, from.y).core(),
                            Vec2::new(to.x, to.y).core(),
                            mover,
                            true,
                            true,
                        )
                    })
                };
                let skip_walk_test = command.flags.first().copied().unwrap_or(false);
                // `HasAnimation` (0x00694E70): a node of the creature's trees for the row.
                let has_clip = |row: i32| performer.clips.contains_key(&row);
                let clip_events = |row: i32| fly_clip(&install.0, clip_tree, &performer, row);
                let flight = paragon_core::carry_out::fly_at(
                    &world.0,
                    object.0,
                    &l,
                    skip_walk_test,
                    personal_space,
                    &walks,
                    &has_clip,
                    &clip_events,
                );
                match flight {
                    paragon_core::carry_out::Fly::Failed(code) => answer = code,
                    paragon_core::carry_out::Fly::Done => {}
                    paragon_core::carry_out::Fly::Play {
                        clip,
                        facing,
                        fraction,
                        no_collision,
                    } => {
                        if no_collision {
                            paragon_core::movement::disable_controller_collision(&mut world.0, object.0); // CALL at 0x007A2F86
                        } else if let Some(events) = fly_clip(&install.0, clip_tree, &performer, clip) {
                            // The clip's own event 0x23 turns the controller off when the clip reaches it
                            // (`CCCreature::OnAnimationEvent` 0x006C0BF0, case 0x23).
                            commands.entity(entity).insert(super::death::ControllerOffAt(
                                now + paragon_core::movement::ms_seconds(events.collision_ms),
                            ));
                        }
                        let seconds = super::performer::step_seconds(
                            &install.0,
                            talks.as_deref(),
                            &world.0,
                            object.0,
                            &performer,
                            clip,
                        );
                        let played = FlyPlay {
                            clip,
                            seconds,
                            placement: paragon_core::sync::Placement {
                                position: Some(l.position),
                                facing: Some(facing),
                                percentage: fraction,
                            },
                        };
                        let mut body = Body {
                            performer: &mut performer,
                            player: &mut player,
                            transitions: &mut transitions,
                            at: &at,
                            walker: &mut walker,
                        };
                        fly_clip_played(&mut commands, entity, &install.0, clip_tree, &mut body, played, now);
                        continue;
                    }
                }
            }
            world.0.complete(object.0, answer);
            continue;
        }
        // A move through several places (`Commands::MoveToPointsStart` 0x007457C0: sub-action 52, 0x007A9BD0), its first run now
        // and one each update after (`multi_move`): the places walked in turn, the way to the next searched ahead, the script
        // told at each, the first again after the last where it loops.
        if command.kind == MOVE_TO_POINTS {
            // Int 2, `GetMovementMode` (0x00745250) as the start asks it at 0x007457C0; a load's resume keeps the saved one.
            let mode = resumed_mode.unwrap_or_else(|| paragon_core::drive::creature_movement_mode(&world.0, object.0));
            let Some(points) = multi_move::Points::of(&command, mode) else {
                world.0.complete(object.0, SUCCESSFUL);
                continue;
            };
            performer.points = Some(points);
            performer.moving = true;
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            let answer = multi_move::step(
                &mut world,
                &install.0,
                &mut cache,
                talks.as_deref(),
                grid.as_deref_mut(),
                object.0,
                &mut body,
                time.delta_secs() * 1000.0,
                false,
            );
            if let Some(answer) = answer.filter(|a| *a != 0) {
                multi_move::end(&mut world, object.0, &mut body, answer);
            }
            continue;
        }
        // A use of an object (CommandUseObject, a click on a placeable), as lib-agent-2 read the
        // engine (sub-actions 4 and 21): a walk to its melee-ring spot (doors::use_spot: the placeable's patch
        // for its state turned by its facing, a 0.5 m margin, the user's PersonalSpace and its InteractRadius
        // out), then EVENT_TYPE_USE queued to it, the user its creator, int 0 whether the user is on its front
        // side; no animation, and the command done once USE is queued. Arrival is any of: within 1.0 of the
        // placeable's centre, no farther from it than the spot is, or on the spot (0x0074D0A0). A path barred by a
        // door (answer 6) ends the command with -9 and the blocker (find_route), the scripts' to answer. The use's checks
        // (sight, the state's actions) and the action kept for GetPlaceableAction are the arrival's (`use_placeable`).
        // A move to a placeable is the same walk: `MoveToObjectStart` (0x00746F00) adds sub-action 4 where the target's slot
        // 0x24 (its placeable cast) is not null, ApproachMelee, which asks the placeable's use spot (its slot 0x98, `GetUseSpot`
        // 0x0074F240) and ends on slot 33's arrival; no sub-action 21 follows it, so nothing is used.
        let to_placeable = command.kind == MOVE_TO_OBJECT
            && command
                .objects
                .first()
                .and_then(|o| world.0.get(*o))
                .is_some_and(|t| t.kind == paragon_core::ObjectType::Placeable);
        if command.kind == USE_OBJECT || to_placeable {
            let uses = command.kind == USE_OBJECT;
            let Some(target) = command.objects.first().copied() else {
                world.0.complete(object.0, FAILED);
                continue;
            };
            let Some(there) = world.0.get(target).map(|o| o.position.glam()) else {
                world.0.complete(object.0, FAILED);
                continue;
            };
            let here = at.translation;
            let personal_space = with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                paragon_core::per_space(f, object.0)
            });
            // A body bag's use radius asks for the appearance it holds (`GetBodyBagPersonalSpace` 0x0074CC30, from
            // `MeleeRingSpot` 0x0074F305), which is cached at the first ask (`CacheBodyBagAppearanceType` 0x0074CB30).
            paragon_core::doors::cache_body_bag_appearance_type(&mut world.0, target, None);
            let ask = |world: &ScriptWorld, retry: bool| {
                grid.as_ref().map_or(Some(there.truncate()), |g| {
                    let target = world.0.get(target)?;
                    let ground = crate::movement::ground::current();
                    // The user's `GetHeight(1)` (0x006A1A30), its eye for the spot's sight test.
                    let eye = world
                        .0
                        .get(object.0)
                        .map_or(paragon_core::DEFAULT_HEAD, paragon_core::head_height);
                    crate::world::doors::use_spot(
                        &install.0,
                        &g.0,
                        target,
                        ground.as_ref(),
                        here,
                        personal_space,
                        eye,
                        retry,
                    )
                })
            };
            let Some(spot) = ask(&world, false) else {
                // COMMAND_FAILED_NO_SPACE_IN_MELEE_RING.
                world.0.complete(object.0, -5);
                continue;
            };
            let spot_floor = grid.as_ref().map_or(0.0, |g| g.0.grid_height_at(spot.core()));
            // ApproachMelee's first run answers 1 where slot 33 says the creature is in reach (`CALL EDX` of [vtable + 0x84] at
            // 0x007AA749, `MOV EAX, 0x1` at 0x007AA74F).
            if paragon_core::approach::in_melee_reach(there.core(), here.core(), spot.extend(spot_floor).core()) {
                if uses {
                    use_placeable(&mut world, &install.0, &mut cache, talks.as_deref(), target, object.0);
                }
                world.0.complete(object.0, SUCCESSFUL);
                continue;
            }
            // The countdown, armed at the approach's first run where float 5 is above 0 (0x007AA6A8).
            let timer = paragon_core::approach::approach_timeout(&command)
                .map(|t| paragon_core::approach::Approach::new(now, Some(t)));
            // ApproachMelee's first run goes on to the move update 0x007A9130 (0x007AA7BA), whose search answers as a
            // move's ([`step_search`]); a -9 there whose blocker is the target asks the spot again.
            performer.searching = Some(Searching {
                command: command.id,
                goal: spot.extend(0.0),
                range: (0.0, 0.0),
                calls: 0,
                then: Then::Use {
                    target,
                    personal_space,
                    retried: false,
                    uses,
                    timer,
                },
            });
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            step_search(
                &mut world,
                &install.0,
                &mut cache,
                talks.as_deref(),
                grid.as_deref_mut(),
                object.0,
                &mut body,
            );
            continue;
        }
        // A move to an object that is no placeable (0x00746F00, commands.md; a placeable's is the use spot's walk above):
        // within float 0's range of it (ApproachRanged, sub-action 15), or, where float 4 is set (MoveAwayFromObject), to the
        // point `flee_goal` finds (0x007A5450, read: a straight walk to a point float 4 from the target, else no path).
        if command.kind == MOVE_TO_OBJECT
            && let Some(target) = command.objects.first().and_then(|o| world.0.get(*o))
        {
            let there = target.position.glam().truncate();
            let here = at.translation.truncate();
            // ApproachRanged (0x007AA200) clamps floats 0 and 1 first (ClampRangeFloats 0x007A2270), tests the band
            // (WithinBand 0x007A3090) and walks to a goal float 1 from the target (`move_update::plain_goal`).
            let (range, least) = paragon_core::approach::clamp_range(
                command.floats.first().copied().unwrap_or(0.0),
                command.floats.get(1).copied().unwrap_or(0.0),
            );
            let away = command.floats.get(4).copied().unwrap_or(0.0);
            // ApproachTargetValid (0x007A59C0, the -7 exit of 0x007AA28B): a dead target, unless flag 13 allows it, or the
            // creature itself with no away distance, is a target gone. (Tested at the start only; the engine tests it on
            // every update of the approach.)
            if paragon_core::approach::target_gone(
                world.0.is_dead(target.id),
                command.flag(13),
                world.0.get(target.id).map(|t| t.area) != world.0.get(object.0).map(|o| o.area),
                command.objects[0] == object.0,
                away,
            ) {
                world.0.complete(object.0, paragon_core::TARGET_DESTROYED);
                continue;
            }
            // Away from a creature (0x007A5450): a point `away` from the target, straight to walk, none else.
            let flee = (away != 0.0).then(|| {
                with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                    paragon_core::per_space(f, object.0)
                })
            });
            // The approach (sub-action 15: 0x00746F00) runs the move update 0x007A9130 from its first run (0x007AA200): a
            // search, as a move's ([`step_search`]), unless the creature is in range already or flees (0x007A5450's straight
            // walk: the goal's RequestPath answers 1 at once).
            // The countdown, armed at the approach's first run where float 5 is above 0 (0x007AA312).
            let timer = paragon_core::approach::approach_timeout(&command)
                .map(|t| paragon_core::approach::Approach::new(now, Some(t)));
            if carry_out::approach_searches(flee.is_some(), here.core(), there.core(), range, least) {
                performer.follow = flee.is_none().then_some(move_update::Follow {
                    command: command.id,
                    target: command.objects[0],
                    seen: there,
                    range: (range, least),
                    allow_dead: command.flag(13),
                });
                performer.searching = Some(Searching {
                    command: command.id,
                    goal: there.extend(0.0),
                    range: (range, least),
                    calls: 0,
                    then: Then::Object { timer },
                });
                let mut body = Body {
                    performer: &mut performer,
                    player: &mut player,
                    transitions: &mut transitions,
                    at: &at,
                    walker: &mut walker,
                };
                step_search(
                    &mut world,
                    &install.0,
                    &mut cache,
                    talks.as_deref(),
                    grid.as_deref_mut(),
                    object.0,
                    &mut body,
                );
                continue;
            }
            let path = grid.as_deref_mut().and_then(|g| {
                if let Some(space) = flee {
                    // The mover as the pathfinder sees it, its class too: a ghost (the wisps) minds no creature's stamp (kind 6).
                    let mover = mover_of(&install.0, &world.0, object.0);
                    // 0x007A5450 lifts the mover's own stamp (LiftObstacle 0x00A627D0 at 0x007A553C) before any candidate and puts it
                    // back on both exits (PlaceObstacle 0x006A3BC0 at 0x007A596D, 0x007A59A3), in place; the target's is not lifted
                    // (DAOLib dev/PATHFINDING.md "The away goal"). Without it a class 0 mover's start cell is kind 6 and the straight
                    // walk (Direct 0x00A626F0) fails at its first sample.
                    let goal = g.0.with_lifted(object.0, |grid| {
                        paragon_core::flee_goal(
                            here.core(),
                            there.core(),
                            away,
                            space,
                            &mut |n| world.0.random_below(n),
                            // IsFree's radius, half the size (`MovementPath::IsFree` 0x00A62A90).
                            &|p, strict| grid.is_free_with(p, space * 0.5, false, strict),
                            &|p| grid.direct(here.core(), p, mover),
                        )
                    })?;
                    let goal = goal.glam();
                    Some(vec![at.translation, goal.extend(g.0.ground(goal.core()))])
                } else {
                    Some(vec![at.translation])
                }
            });
            match path {
                Some(path) if path.len() >= 2 => {
                    // The path is the whole walk here, its start the creature's place and its goal the away goal (`SetStart` 0x00A62990,
                    // `SetGoal` 0x00A629C0 in `RequestPath` 0x0073EA80).
                    let (start, goal) = (path[0].core(), path[path.len() - 1].core());
                    walker.running = runs(
                        run_flag(&command),
                        fighting(&world.0, object.0),
                        start,
                        goal,
                        &path.iter().map(|p| p.core()).collect::<Vec<_>>(),
                    );
                    // Away from the target: the away goal is vector 1, float 2 = float 0 - float 1 (0x007A99E5's twin, 0x007AA2B5).
                    performer.band = path
                        .last()
                        .map(|g| move_update::Band::ranged(g.truncate(), range, least));
                    walker.path = path.core();
                    walker.next = 1;
                    performer.moving = true;
                    performer.approach_timer = timer;
                    performer.begin_move(&mut walker, &mut player, &mut transitions);
                }
                Some(_) => world.0.complete(object.0, SUCCESSFUL),
                None => world.0.complete_no_path(object.0),
            }
            continue;
        }
        // Moves and jumps: to a location's place, or to an object's.
        if matches!(
            command.kind,
            MOVE_TO_LOCATION | MOVE_TO_OBJECT | JUMP_TO_LOCATION | JUMP_TO_OBJECT
        ) {
            let target = match command.kind {
                MOVE_TO_LOCATION | JUMP_TO_LOCATION => command.location.map(|l| l.position),
                _ => command
                    .objects
                    .first()
                    .and_then(|o| world.0.get(*o))
                    .map(|o| o.position),
            };
            let Some(target) = target.glam() else {
                if trace {
                    info!(
                        "{now:.2} s: object {} has no target to move to ({:?})",
                        object.0, command.objects
                    );
                }
                // CommandMoveToObject's start (0x00746F00) with an id that names no object adds no sub-action, and a
                // command with none ends in success (DAOLib dev/script_commands/commands.md); the others fail.
                world.0.complete(object.0, carry_out::no_target_status(command.kind));
                continue;
            };
            // A jump (`Commands::JumpToObjectStart` 0x007426D0 adds sub-action 32, `JumpToLocationStart` 0x00742770 sub-action 33,
            // and each answers 0 for no object; their reach is `carry_out::jump_reach`; DAOLib dev/PATHFINDING.md, B): to
            // GetSafeLocation's point about the target, reachable, on the ground; with none the command
            // fails and the creature stays. Without a grid, the target as given. A jump to an object
            // aims at `jump_spot` (0x006AA440): a follower sent to the controlled creature takes its
            // slot of the arrival formation, another creature target a spot at both personal spaces.
            if matches!(command.kind, JUMP_TO_LOCATION | JUMP_TO_OBJECT) {
                // JumpToLocation's own refusals (`CSSubActionHandler::JumpToLocation` 0x007A4100): the creature dead (slot 0x1D0
                // answering 1, 0x007A41A5) or the location's area none (`GetAreaById` null, 0x007A41AD) fails the command; a
                // creature in no area that is a hero (+0x7D4 is 1) answers 0, the sub-action left as it is (0x007A41CA).
                let jump_area = (command.kind == JUMP_TO_LOCATION)
                    .then(|| command.location.map_or(paragon_core::OBJECT_INVALID, |l| l.area));
                if let Some(area) = jump_area {
                    if world.0.creature_dead(object.0)
                        || world
                            .0
                            .get(area)
                            .is_none_or(|a| a.kind != paragon_core::ObjectType::Area)
                    {
                        world.0.complete(object.0, FAILED);
                        continue;
                    }
                    let in_area = world.0.get(object.0).and_then(|o| world.0.get(o.area)).is_some();
                    if !in_area && world.0.is_hero(object.0) {
                        continue;
                    }
                }
                // A placeable's branch of JumpToObject (0x007A3DC0): its use point nearest its place, the creature turned to
                // face it (`jump_point_of_placeable`).
                let mut face = None;
                let target = match (command.kind, command.objects.first()) {
                    (JUMP_TO_OBJECT, Some(&to)) => {
                        with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                            match paragon_core::jump_point_of_placeable(f.world, f.data, to) {
                                Some((spot, way)) => {
                                    face = (way.x != 0.0 || way.y != 0.0)
                                        .then(|| paragon_core::math::Vec3::from_angle(way.to_angle()));
                                    Some(spot)
                                }
                                None => paragon_core::jump_spot(f, object.0, to),
                            }
                        })
                        .map_or(target, |spot| spot.glam())
                    }
                    // JumpToLocation (0x007A4100): a party member sent onto the controlled creature's own spot takes its slot
                    // of the arrival formation (0x007A426A, `PlaceInPartyFormation` 0x006AA440).
                    (JUMP_TO_LOCATION, _) => paragon_core::place_in_party_formation(
                        // 0x007A426A in JumpToLocation (0x007A4100)
                        &world.0,
                        object.0,
                        target.core(),
                    )
                    .glam(),
                    _ => target,
                };
                let reach = carry_out::jump_reach(command.kind);
                // Both executors call GetSafeLocation with creatureCheck 1 (0x007A4100 and JumpToObject's, DAOLib
                // dev/PATHFINDING.md section 8B): the spot is clear of the other creatures' discs, so a party sent to
                // one waypoint stands apart, not stacked. Read 2026-11-01 (paragon-agent-2, two readings): the segment
                // test 0x0073D780 returns blocked where CreatureContactTest 0x0073D570 answers false for a disc it
                // crosses, and with its modes 0 (the trailing arguments here) it always does: any disc blocks.
                let probe = with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                    f.safe_probe(object.0, true)
                });
                // The walk grid held is the creature's area's: a location in another area has none here to ask.
                let jump_grid = grid
                    .as_ref()
                    .filter(|_| jump_area.is_none_or(|a| world.0.get(object.0).is_some_and(|o| o.area == a)));
                let target = match jump_grid {
                    Some(g) => {
                        // Reachable: a jump to a location asks its command's flag 0 (0x007A4166, kept 0x007A4178, pushed
                        // 0x007A4272..0x007A427D), which CommandJumpToLocation sets (0x00670010); a jump to an object asks 0
                        // (`push 0` at 0x007A3F20). DAOLib PATHFINDING.md a91beef.
                        let reachable = carry_out::jump_reachable(&command);
                        match crate::movement::walk::safe_spot(&g.0, target.to_array(), reach, reachable, None, &probe)
                        {
                            Some(spot) => Vec3::from_array(spot),
                            None => {
                                // GetSafeLocation answered other than 1 (`JNZ` 0x007A42A4 to 0x007A436C): the movement path is cleared
                                // (`MovementPath::Clear` 0x00A62F30 on `Movement`, no stop requested) and the sub-action answers -1.
                                if command.kind == JUMP_TO_LOCATION {
                                    walker.clear_path();
                                }
                                world.0.complete(object.0, FAILED);
                                continue;
                            }
                        }
                    }
                    None => target,
                };
                // The safe spot found (GetSafeLocation answered 1: 0x007A3F40 in JumpToObject 0x007A3C80, 0x007A42A1 in JumpToLocation
                // 0x007A4100), the creature's sync effects end before it is placed (`EffectsHolder::RemoveSyncEffects` 0x007A0DC0, called at
                // 0x007A3F48 and 0x007A42AD on its holder +0x70). `SyncAlign::SetRate(0)` and `StopPartnerRate` follow (CALLs 0x007C1690 at
                // 0x007A42C0 and 0x007C1EA0 at 0x007A42C7); no creature holds a sync-align record in the world (combat/decay.rs), so
                // there is no rate to stop.
                with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                    f.remove_sync_effects(object.0);
                    // Then the creature lets go of its pair: `SyncAlign::SetRate(0)` (0x007A3F5B, 0x007A42C0) and `StopPartnerRate`
                    // (0x007A3F62, 0x007A42C7), on the safe spot found (JumpToLocation's 0x007A42A4).
                    paragon_core::animation::sync_align::set_rate(f.world, object.0, 0.0); // CALL 0x007C1690 at 0x007A42C0, 0x007A3F5B
                    paragon_core::animation::sync_align::stop_partner_rate(f.world, object.0); // CALL 0x007C1EA0 at 0x007A42C7, 0x007A3F62
                });
                // A location in another area (the creature's current area differing, 0x007A42F3): the creature is added to it through
                // slot 0xF8 (`SetLocation`, which carries the areas of effect it holds there), the orientation stored as it is
                // (0x007A4359).
                if let Some(area) = jump_area
                    && world.0.get(object.0).is_some_and(|o| o.area != area)
                {
                    let orientation = command.location.map(|l| l.vector());
                    with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                        f.set_location(object.0, area, target.core(), orientation);
                    });
                    walker.stop_movement(true);
                    world.0.complete(object.0, SUCCESSFUL);
                    continue;
                }
                // The jump ends in SetPosition, whose snap (0x006B1790, placement.rs) moves the creature off a shape or
                // another creature's controller its capsule would overlap there.
                let target = with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                    f.snap_placement(object.0, target.core())
                });
                let target = target.glam();
                at.translation = target;
                // SetPositionBase stores the place at once: the next creature's jump this frame (a party sent to one
                // waypoint) reads it among the creatures' discs.
                // A jump to a location then stores the location's orientation vector as it is (`CCObject::SetOrientation` at
                // 0x007A4359 in `CSSubActionHandler::JumpToLocation` 0x007A4100), (0, 0, 0) for one never set; the model
                // takes its yaw (0x00A5CBE0).
                if command.kind == JUMP_TO_LOCATION
                    && let Some(l) = command.location
                {
                    face = Some(l.vector());
                }
                if let Some(o) = world.0.get_mut(object.0) {
                    o.position = target.core();
                    match (command.kind, command.location, face) {
                        (JUMP_TO_LOCATION, Some(l), _) => o.orientation = l.vector(),
                        (_, _, Some(facing)) => o.orientation = facing,
                        _ => {}
                    }
                }
                if let Some(facing) = face {
                    walker.orientation = facing;
                    at.rotation = crate::vector::yaw_rotation(facing);
                }
                // The jump commands re-attach the creature's own areas of effect (0x006B3070, DAOLib
                // dev/script_commands/aoe.md): they are set where it landed, as walking never does.
                with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                    f.carry_attached(object.0);
                });
                walker.stop_movement(true);
                world.0.complete(object.0, SUCCESSFUL);
                continue;
            }
            // #34: a group move's member sets off after its delay (paragon-core's MOVE_DELAY).
            if let Some(due) = carry_out::move_start_at(&command, now) {
                performer.start_at = Some(due);
                continue;
            }
            // The first call of the move's search, in the start's own update (sub-action 14's first run goes on to the move
            // update, 0x007A9BB9): an answer due on a later call is answer 4 now, asked again on the next update.
            performer.searching = Some(Searching {
                command: command.id,
                goal: target,
                range: (0.0, 0.0),
                calls: 0,
                then: Then::Move {
                    location: command.kind == MOVE_TO_LOCATION,
                    retarget: false,
                    asked: target,
                },
            });
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            step_search(
                &mut world,
                &install.0,
                &mut cache,
                talks.as_deref(),
                grid.as_deref_mut(),
                object.0,
                &mut body,
            );
            continue;
        }
        // A PlayAnimation, stepped as the exe's sub-action runs it (step_animation); it may end
        // on its first step.
        if command.kind == PLAY_ANIMATION {
            // Resumed (flag 0 set): at the animation and the phase the record names, for what is left of its step. The exe's
            // handler makes no play call then (0x007A4390); the clip the creature shows is the loop the loader plays from its
            // start (`CCObject::LoadFromStruct` 0x00698ED0, ObjectLoopingAnimation), the step's phase 1
            // ([`carry_out::resumed_clip_plays`]); a one-shot's step runs out with the creature standing.
            if let Some((animation, phase, saved)) = resumed_animation {
                // The step is where the record puts it: TimeIndex gone of Length, and the record's other fields as read (a
                // save taken now keeps them).
                let length = saved.length_ms.max(0) as f32 / 1000.0;
                let elapsed = (saved.elapsed_ms.max(0) as f32 / 1000.0).min(length);
                performer.animation = Some(PlayingAnimation::resumed(&command, animation, phase));
                if carry_out::resumed_clip_plays(phase)
                    && let Some(&(node, _)) = performer.clips.get(&animation)
                {
                    // The loader records it as the current animation (`SetCurrentAnimation` at 0x00699045).
                    transitions.play(&mut player, animation, node, BLEND).repeat();
                }
                performer.until = Some(now + length - elapsed);
                performer.step = Some((now - elapsed, length));
                performer.kept = Some(saved);
                continue;
            }
            performer.kept = None;
            // The tree change a kind 0 or 1 carries is sub-action 5 at the front: carried out before the clip plays.
            if let Some((order, true)) = paragon_core::performing::animation_tree_order(&command)
                && let Some(o) = world.0.get_mut(object.0)
            {
                o.creature.tree_orders.push(order);
            }
            performer.animation = Some(PlayingAnimation::new(&command));
            let mut body = Body {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: &at,
                walker: &mut walker,
            };
            step_animation(
                &mut world.0,
                &install.0,
                object.0,
                &mut body,
                now,
                &mut trace_lines,
                trace,
            );
            continue;
        }
        // A deathblow is `deathblow`'s, from the next frame.
        if command.kind == paragon_core::DEATHBLOW {
            continue;
        }
        match carry_out::wait_end(&command, now) {
            Some(until) => performer.until = Some(until),
            None => world.0.complete(object.0, FAILED),
        }
    }
    // The root motions the attacks asked for: a swing's lunge, a side turn attack's placement.
    for ask in motions {
        let object = ask.object();
        if let super::attack::MotionAsk::PartnerClip {
            row,
            looping,
            placement,
            ..
        } = ask
        {
            if let Some((entity, _, performer, mut player, mut transitions, at, walker, _, _, tree)) =
                creatures.iter_mut().find(|(_, o, ..)| o.0 == object)
                && let Some((node, length)) = performer.clips.get(&row).copied()
            {
                // `PlayClipTimed` 0x007A4D50 blends at 3.0 from a share of 0.01 (0x007A4D83), else -1.0; the code -2.0 is a fifth of
                // the clip's milliseconds (`PlayClipWithPlacement` 0x007A6C10, `Animation::BlendLength` 0x00694FE0).
                use paragon_core::performing::{BLEND_CODE_FIFTH, blend_length};
                let fifth_ms = blend_length((length * 1000.0) as i32, BLEND_CODE_FIFTH); // 0x007A44C2
                let blend = match placement {
                    Some(p) if p.percentage >= 0.01 => super::performer::TRANSITION_BLEND, // 0x007A4D83
                    Some(_) => std::time::Duration::ZERO,
                    None => std::time::Duration::from_millis(fifth_ms.max(0) as u64),
                };
                let played = transitions.play(&mut player, row, node, blend);
                if looping {
                    played.repeat();
                }
                if let (Some(placement), Some(tree)) = (placement, tree) {
                    super::performer::effects::start_motion(
                        &mut commands,
                        entity,
                        &install.0,
                        tree,
                        &performer,
                        row,
                        length,
                        at.translation,
                        walker.orientation,
                        Some(placement),
                    );
                }
            }
            continue;
        }
        let Some((entity, _, performer, _, _, at, walker, _, _, tree)) =
            creatures.iter().find(|(_, o, ..)| o.0 == object)
        else {
            continue;
        };
        match ask {
            super::attack::MotionAsk::Lunge { to, rate, .. } => {
                commands
                    .entity(entity)
                    .insert(crate::creature::root_motion::RootMotion::lunge(
                        at.translation,
                        walker.orientation,
                        to,
                        paragon_core::LUNGE_MS,
                        rate,
                    ));
            }
            super::attack::MotionAsk::PartnerClip { .. } => {}
            super::attack::MotionAsk::Placed {
                row,
                seconds,
                placement,
                ..
            } => {
                if let Some(tree) = tree {
                    super::performer::effects::start_motion(
                        &mut commands,
                        entity,
                        &install.0,
                        tree,
                        performer,
                        row,
                        seconds,
                        at.translation,
                        walker.orientation,
                        Some(placement),
                    );
                }
            }
        }
    }
    projectile_sounds.write_batch(shots);
    arrows_seen.write_batch(arrows);
}

/// A flight clip's events as `CSSubActionHandler::Fly` (0x007A2B60) reads them: the creature's node for the row
/// (`AnimBase::FindNodeByAnimationId`), none where it has none; its first event 0x23 (collision off) and 0x24 (impact) in
/// milliseconds, -1 for none (`AnimBase::ClipEventsEntry::GetEventTimeMs` 0x00A38780, CALLs at 0x007A2F7A and 0x007A2F9D), and
/// its length (`CCCreature::AnimationLength`).
fn fly_clip(
    install: &daolib_sys::Index,
    clip_tree: Option<&crate::world::level::ClipTree>,
    performer: &Performer,
    row: i32,
) -> Option<carry_out::FlyClip> {
    /// `GetEventTimeMs`'s answer for a clip with no such event.
    const NO_EVENT: i32 = -1;
    /// `OnAnimationEvent`'s case 0x23 (0x006C0BF0): the controller turned off.
    const COLLISION_OFF_EVENT: u32 = 0x23;
    /// The flight's impact, whose share of the clip ends the placement's ease (0x007A2F9D).
    const IMPACT_EVENT: u32 = 0x24;
    let &(_, seconds) = performer.clips.get(&row)?;
    let file = clip_tree.and_then(|tree| super::performer::row_file(install, tree, performer, row).map(|(f, _)| f));
    let event = |id: u32| {
        file.as_deref()
            .and_then(|f| super::performer::clip_event_ms(install, f, id))
            .unwrap_or(NO_EVENT)
    };
    Some(carry_out::FlyClip {
        collision_ms: event(COLLISION_OFF_EVENT),
        impact_ms: event(IMPACT_EVENT),
        length_ms: (seconds * paragon_core::ai_slice::MS_PER_SECOND) as i32,
    })
}

/// What a flight's sub-action 37 plays, as `CSSubActionHandler::Fly` (0x007A2B60) fills its data: int 0 the clip, flags 1 and 2
/// (the place and the yaw placed), vector 1 the point, float 2 the facing and float 1 the impact's share; and the clip's step.
struct FlyPlay {
    clip: i32,
    /// `CCCreature::AnimationStepLength` (CALL 0x006957A0 at 0x007A4457) of the clip: sub-action 37's time with its flag 4 and
    /// int 4 unset, and the length `ApplyAnimationPlacement` takes its end time from.
    seconds: f32,
    placement: paragon_core::sync::Placement,
}

/// A flight's sub-action 37 (`CSSubActionHandler::PlayAnimation` 0x007A4390) on its first run. The clip is played at the commands'
/// blend 2.5, its int 7 unset. `ApplyAnimationPlacement` (0x007A3370) sets the root motion's target place (flag 1, vector 1) and
/// target yaw (flag 2, float 2), clears the movement controller's desired facing (`SetDesiredFacing` of the zero vector, CALL at
/// 0x007A33CB) and ends the ease at float 1 of the step, at least 101 ms ([`paragon_core::sync::end_ms`]). Only a clip with a gob
/// track moves the creature (`start_motion`). The walk is dropped (`CCCreature::DropWalk`), and the command lasts the step: its
/// end is the sub-action's answer 1 (the performer's `until`).
fn fly_clip_played(
    commands: &mut Commands,
    entity: Entity,
    install: &daolib_sys::Index,
    clip_tree: Option<&crate::world::level::ClipTree>,
    body: &mut Body<'_>,
    played: FlyPlay,
    now: f32,
) {
    if let Some(&(node, _)) = body.performer.clips.get(&played.clip) {
        body.transitions.play(body.player, played.clip, node, BLEND);
    }
    if let Some(tree) = clip_tree {
        super::performer::effects::start_motion(
            commands,
            entity,
            install,
            tree,
            &*body.performer,
            played.clip,
            played.seconds,
            body.at.translation,
            body.walker.orientation,
            Some(played.placement),
        );
    }
    body.walker.desired_facing = paragon_core::math::Vec3::ZERO;
    body.walker.drop_walk();
    body.performer.until = Some(now + played.seconds.max(0.0));
}

/// PARAGON_MOVE="tag,x,y": the creature of that tag is given CommandMoveToLocation to (x, y) in the
/// game's coordinates once the area is up, for trying moves where no script asks for one.
pub(super) fn test_move(mut world: ResMut<ScriptWorld>, time: Res<Time>, mut done: Local<bool>) {
    if *done || time.elapsed_secs() < 3.0 {
        return;
    }
    *done = true;
    let Ok(spec) = std::env::var("PARAGON_MOVE") else {
        return;
    };
    let Some((tag, x, y)) = carry_out::parse_move(&spec) else {
        warn!("PARAGON_MOVE wants \"tag,x,y\"");
        return;
    };
    let Some(object) = world.0.by_tag(tag, 0) else {
        warn!("PARAGON_MOVE: no object tagged {tag}");
        return;
    };
    let area = world.0.get(object).map_or(0, |o| o.area);
    if let Some(o) = world.0.get_mut(object) {
        o.commands.clear();
    }
    world.0.add_command(object, carry_out::test_move_command(area, x, y));
    info!("PARAGON_MOVE: {tag} (object {object}) to {x}, {y}");
}

pub(super) use carry_out::speak_to;
use paragon_core::executing_effect_subactions;
use paragon_core::performing::is_animation_active;

/// Sub-action 12's first step (`carry_out::talk_waits`, Talk 0x007A3700): a target gone or dead fails the command (-1); else
/// the talk waits a step, and the next speaks ([`Performer::talk_due`]).
pub(super) fn begin_talk(
    world: &mut paragon_core::World,
    performer: &mut Performer,
    target: u32,
    speaker: u32,
    file: String,
) {
    let mut started = false;
    match carry_out::talk_waits(world, target, &mut started) {
        Ok(_) => performer.talk_due = Some((target, file)),
        Err(answer) => world.complete(speaker, answer),
    }
}

/// One run of `CSSubActionHandler::TurnToward` (0x007A51F0, `paragon_core::turn_toward_run`) for a command's own turn from
/// `facing` toward `target`, both the walker's radians: the way is the target facing's unit vector (atan2(-x, y) of it).
fn turn_run(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    object: u32,
    orientation: paragon_core::math::Vec3,
    way: paragon_core::math::Vec3,
) -> paragon_core::TurnRun {
    with_functions(world, install, cache, talks, |f| {
        paragon_core::turn_toward_run(f, object, way, orientation.to_angle())
    })
}

/// The use itself, sub-action 21 (`CSSubActionHandler::UseObject` 0x007A78F0) on arrival: the target gone or dead (-3) or out
/// of the user's line of sight (-1, `Combat::LineOfSight`: the placeable branch's ray, [`super::attack::shot_sight`]) fails
/// the command at once (`carry_out::use_check`); a target that is not a placeable is done with no event; a body bag whose
/// creature is still there is filled (0x006B9620, `paragon_core::fill_body_bag`); then the command's action must be one the
/// placeable's state offers (-1 else), is kept as its +0x68C, and EVENT_TYPE_USE (14) or the trap follows
/// (`carry_out::use_object`). A failure ends the command here (its sub-action's answer, 0x0073D3C3), so the callers' success
/// after it finds no command to end.
pub(super) fn use_placeable(
    script: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    target: u32,
    user: u32,
) {
    let ground = crate::movement::ground::current();
    let ray = with_functions(script, install, cache, talks, |f| {
        paragon_core::attack_sight_ray(f, user, target)
    });
    let sees = super::attack::shot_sight(ground.as_ref(), ray, target);
    let tag = |world: &paragon_core::World| world.get(target).map_or("?", |o| o.tag.as_str()).to_owned();
    let answer = match carry_out::use_check(&script.0, target, user, sees) {
        Err(failure) => failure,
        Ok(false) => SUCCESSFUL,
        Ok(true) => {
            with_functions(script, install, cache, talks, |f| {
                paragon_core::fill_body_bag(f, target)
            });
            let action = script
                .0
                .get(user)
                .and_then(|o| o.current.as_ref())
                .filter(|c| c.kind == USE_OBJECT)
                .and_then(|c| c.ints.first().copied())
                .unwrap_or(0);
            let data = crate::scripting::install_data::InstallData::new(install, talks);
            carry_out::use_object(&mut script.0, Some(&data), target, user, action)
        }
    };
    info!("use {}: {answer}", tag(&script.0));
    if answer != SUCCESSFUL {
        script.0.complete(user, answer);
    }
}

/// The sub-actions of the command under way that a save keeps for the wait and the animation
/// (`paragon_core::carry_out::live_subactions`), the command's saved ints and flags those of the save's layout
/// (`saved_from_command`).
pub(crate) fn live_subactions(
    command: &CommandData,
    until: Option<f32>,
    animating: Option<(&PlayingAnimation, (f32, f32))>,
    kept: Option<&paragon_core::Subaction>,
    now: f32,
) -> Option<Vec<paragon_core::Subaction>> {
    carry_out::live_subactions(command, until, animating, kept, now, &|c| {
        let data = crate::save::savecommand::saved_from_command(c).data;
        (data.ints, data.bools)
    })
}

/// The running game's commands' sub-actions for a save, derived from the performers when it is taken (no per-frame copy:
/// `live_subactions`): what `capture` asks of an object and its command under way.
pub(crate) fn live_of(
    world: &bevy::ecs::world::World,
) -> impl Fn(u32, &CommandData) -> Option<Vec<paragon_core::Subaction>> + '_ {
    let script = world.get_resource::<ScriptWorld>();
    let now = script.map_or(0.0, creature_clock);
    let mut held = std::collections::HashMap::new();
    for entity in world.iter_entities() {
        if let (Some(object), Some(performer)) = (entity.get::<ScriptObject>(), entity.get::<Performer>()) {
            let animating = performer.animation.clone().zip(performer.step);
            held.insert(
                object.0,
                (
                    performer.until,
                    animating,
                    performer.kept.clone(),
                    performer.points.as_ref(),
                ),
            );
        }
    }
    move |object, command| {
        if command.kind == paragon_core::EXECUTE_EFFECT {
            return executing_effect_subactions(&script?.0, object); // 0x00743C70, the save's write of the sub-action
        }
        let (until, animating, kept, points) = held.get(&object)?;
        // A walk through places is saved as its sub-action 52 (0x00743C70), so a load walks on from the place it was walking
        // to (int 5), not from the command's first.
        if command.kind == MOVE_TO_POINTS {
            return points.and_then(|p| p.saved(command)).map(|s| vec![s]);
        }
        live_subactions(
            command,
            *until,
            animating.as_ref().map(|(p, s)| (p, *s)),
            kept.as_ref(),
            now,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The save's layout feeds the core's `live_subactions` (SubAction::Write 0x00743C70): an animation under way is kept with the
    /// animation now playing and its phase, and `resume_of` reads it back.
    #[test]
    fn an_animation_under_way_is_kept_in_the_saves_layout() {
        let play = CommandData {
            kind: PLAY_ANIMATION,
            ints: vec![5, 1, 0, 1],
            ..CommandData::default()
        };
        let playing = PlayingAnimation::resumed(&play, 9, 2);
        let subs = live_subactions(&play, Some(13.0), Some((&playing, (11.0, 2.0))), None, 12.25)
            .expect("an animation is kept");
        assert_eq!((subs[0].ints[0], subs[0].ints[3]), (9, 2));
        assert!(subs[0].flags[0]);
        assert!(matches!(
            carry_out::resume_of(&play, &subs),
            carry_out::Resume::Animation {
                animation: 9,
                phase: 2,
                ..
            }
        ));
    }

    /// `CCObject::ApplyShownInRoomFlag` (0x0069A7A0) shows a creature's models by `GetShownInRoom` (vtable +0x138), which the
    /// client update makes from its room's darkness (`RefreshIsInParty` 0x006BD4D0, below 0.7): a creature in a room seen before
    /// (0.7) is not drawn, as one never seen (1.0) is not; one in view is. Any other object goes by its room's seen state alone.
    #[test]
    fn a_creature_in_a_room_seen_before_is_not_drawn_and_a_placeable_is() {
        use paragon_core::room_rules::{DARK_HIDDEN, DARK_SEEN_BEFORE, RoomVisibility};
        let mut world = paragon_core::World::default();
        let area = world.module();
        let creature = world.add(
            paragon_core::ObjectType::Creature,
            "c",
            "c",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        let placeable = world.add(
            paragon_core::ObjectType::Placeable,
            "p",
            "p",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        let rooms = RoomVisibility::default();
        for (darkness, drawn) in [
            (Some(0.0), true),
            (Some(DARK_SEEN_BEFORE), false),
            (Some(DARK_HIDDEN), false),
        ] {
            paragon_core::refresh_shown_in_room(&mut world, creature, darkness);
            assert_eq!(
                shown_in_its_room(&world, &rooms, creature),
                drawn,
                "darkness {darkness:?}"
            );
            assert!(
                shown_in_its_room(&world, &rooms, placeable),
                "a placeable in a room seen is drawn"
            );
        }
        let mut never_seen = RoomVisibility::default();
        never_seen.hidden.insert(placeable);
        assert!(!shown_in_its_room(&world, &never_seen, placeable));
    }

    /// `CCCreature::GetShownInRoom` (0x006A0E70), which `ApplyShownInRoomFlag` asks: a stealthed creature outside the party is not
    /// drawn in a room in view; a stealthed party member is.
    #[test]
    fn a_stealthed_creature_outside_the_party_is_not_drawn() {
        let mut world = paragon_core::World::default();
        let hero = world.hero();
        let area = world.get(hero).unwrap().area;
        let other = world.add(
            paragon_core::ObjectType::Creature,
            "o",
            "o",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        let rooms = paragon_core::room_rules::RoomVisibility::default();
        for c in [hero, other] {
            world.get_mut(c).unwrap().state.insert("stealth", 1);
            paragon_core::refresh_shown_in_room(&mut world, c, Some(0.0));
        }
        assert!(shown_in_its_room(&world, &rooms, hero));
        assert!(!shown_in_its_room(&world, &rooms, other));
    }
}
