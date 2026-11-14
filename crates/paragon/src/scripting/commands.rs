//! Each creature's current command carried out on its entity, step by step (`carry_out`, over core's
//! `paragon_core::carry_out::step_commands`, whose rule it is: moves, turns, waits, a conversation begun, a placeable used, a
//! command a load put back resumed); and the creature's combat or exploring stance and its being drawn as active.

use super::attack::{Attacking, Body};
use super::install_data::InstallData;
use super::interact;
use super::performer::{BLEND, MOVE_BLEND, Performer, play_overlay_animation, sheathing, step_animation};
use super::{ScriptCache, ScriptObject, ScriptTrace, ScriptWorld, creature_clock, with_world_functions};
use crate::creature::clipset::{ClipSet, PAUSE_ROW};
use crate::vector::{ToCore, ToGlam};
use bevy::animation::graph::AnimationNodeIndex;
use bevy::prelude::*;
use paragon_core::CommandData;
use paragon_core::carry_out::{self, Carrying, CommandHost, Outcome, StepCx, step_commands};
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::movement::movement_controller::MovementController;
use paragon_core::movement::walkgrid::WalkGrid;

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
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &mut crate::world::level::Walker,
        Option<&crate::creature::update_gate::UpdateGate>,
    )>,
    mut trace_lines: ResMut<ScriptTrace>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut projectile_sounds: MessageWriter<crate::audio::creature_sound::ProjectileSound>,
    mut arrows_seen: MessageWriter<crate::render::arrows::ArrowSeen>,
) {
    let now = creature_clock(&world);
    // RequestPath lifts and puts back a mover's stamp in place (`paragon_core::move_update::request_path`): not a change the
    // grid's other readers are told of, as the stamps' own sync's are not (`creature_stamps::sync`).
    let mut grid = grid.as_mut().map(|g| g.bypass_change_detection());
    let trace = super::script_trace();
    let mut shots = Vec::new();
    let mut arrows = Vec::new();
    // The walkers the dialogue mode's leave let go have their wait's timer set to 0 (`GameModeDialog::Leave` 0x006910D0's loop over
    // +0x2F4), before the creature's movement tick below counts it.
    let released = world.0.take_released_walkers();
    for (object, mut performer, mut player, mut transitions, mut walker, gate) in &mut creatures {
        if released.contains(&object.0) {
            performer.carrying.blocked.release();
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
        // The creature's movement tick (`CCCreature::UpdateMovement` 0x006BB890, `Carrying::movement_tick`), counted in the
        // update's whole milliseconds (`ftol(dt x 1000)` at 0x006BB8B0, which truncates; the dt is the throttle's,
        // `ThrottleUpdate` 0x006A5200: all the time since the last passing frame). Slot 0x160 is the client update of every listed
        // object, so a conversation's participant (World.frozen), whom `CCCreature::Update` skips, goes on counting; only a held
        // world, a pause or a mode that does not run the world stops it.
        let tick_dt = (!world.0.client_update_held())
            .then(|| crate::creature::update_gate::UpdateGate::dt(gate, time.delta_secs()))
            .flatten();
        if let Some(dt) = tick_dt
            && performer
                .carrying
                .movement_tick(&mut walker.controller, paragon_core::movement::controller_ms(dt))
        {
            trace_lines.push(format!(
                "{now:.2} s: object {} waits for a creature in its way",
                object.0
            ));
            let pause = performer.pause;
            transitions.play(&mut player, PAUSE_ROW, pause, BLEND).repeat();
        }
    }
    projectile_sounds.write_batch(shots);
    arrows_seen.write_batch(arrows);
}

/// The current command of the creature whose turn it is in the world pass ([`super::world_pass::PassCreature`]) carried
/// out: its update's command step (`CCObject::StepCommands` 0x0073D320, `paragon_core::carry_out::step_commands`, the last call
/// of `CCCreature::Update`), after the step's head has ended a finished success (`paragon_core::end_finished_command`, in the
/// turn). The step's rule is core's; this gives it the creature's components ([`CommandBody`]) and runs the carriers it hands
/// back: an attack's (`Attacking::carry_out`) and an interaction's animation (`interact::tick`). Then the root motions the
/// attacks and interactions asked for are put on their creatures.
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
    // RequestPath lifts and puts back a mover's stamp in place (`paragon_core::move_update::request_path`): not a change the
    // grid's other readers are told of, as the stamps' own sync's are not (`creature_stamps::sync`).
    let mut grid = grid.as_mut().map(|g| g.bypass_change_detection());
    let log = super::script_trace();
    let frame_ms = time.delta_secs() * paragon_core::MS_PER_SECOND;
    let area = super::route::Area::new(&install.0);
    let scene = area.scene();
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
        let object = object.0;
        // Its milliseconds are those since its last update (ObjectTimer +8, 0x006FA1D0).
        let update_ms = world.0.update_ms(object, frame_ms);
        let outcome = {
            let mut host = CommandBody {
                performer: &mut performer,
                player: &mut player,
                transitions: &mut transitions,
                at: at.reborrow(),
                walker: &mut walker,
                motion: motion.as_deref_mut(),
                commands: &mut commands,
                entity,
                clip_tree,
                install: &install.0,
                talks: talks.as_deref(),
                ground: ground.as_deref(),
                trace: &mut trace_lines,
                log,
            };
            with_world_functions(&mut world.0, &install.0, &mut cache, talks.as_deref(), |f| {
                let mut cx = StepCx {
                    f,
                    ctx: area.context(&scene),
                    grid: grid.as_deref_mut().map(|g| &mut g.0),
                    object,
                    now,
                    frame_ms,
                    update_ms,
                };
                step_commands(&mut cx, &mut host)
            })
        };
        let mut body = Body {
            performer: &mut performer,
            player: &mut player,
            transitions: &mut transitions,
            at: &at,
            walker: &mut walker,
        };
        match outcome {
            Outcome::Done => {}
            // S5: an attack begun or under way goes on.
            Outcome::Attack => Attacking {
                ground: ground.as_deref(),
                now,
                ms: update_ms,
                grid: grid.as_deref_mut(),
                world: &mut world,
                install: &install.0,
                cache: &mut cache,
                talks: talks.as_deref(),
                trace: &mut trace_lines,
                log,
                shots: &mut shots,
                arrows: &mut arrows,
                motions: &mut motions,
            }
            .carry_out(object, &mut body),
            // An interact command's sync animation stepped (sub-action 53); its end handler (0x007472E0) once it ends.
            Outcome::Interact => {
                if interact::tick(
                    &mut world,
                    &install.0,
                    object,
                    &mut body,
                    now,
                    &mut trace_lines,
                    &mut motions,
                ) {
                    interact::finish(&mut world, object, &mut at, ground.as_deref(), true);
                }
            }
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

/// What a creature's command step asks of its body and the level ([`CommandHost`]): its components for the frame, the
/// install's files and the physics scene. The rule is core's; this plays the clips, places the root motion and the drawing,
/// and asks the level's searches and rays.
struct CommandBody<'a, 'w, 's> {
    performer: &'a mut Performer,
    player: &'a mut AnimationPlayer,
    transitions: &'a mut ClipSet,
    /// The creature's drawing, written only where the step places it (a jump, a snap to the ground).
    at: Mut<'a, Transform>,
    walker: &'a mut crate::world::level::Walker,
    motion: Option<&'a mut crate::creature::root_motion::RootMotion>,
    commands: &'a mut Commands<'w, 's>,
    entity: Entity,
    clip_tree: Option<&'a crate::world::level::ClipTree>,
    install: &'a daolib_sys::Index,
    talks: Option<&'a crate::conversation::dialogue::Talks>,
    ground: Option<&'a crate::movement::ground::Ground>,
    trace: &'a mut ScriptTrace,
    /// PARAGON_SCRIPT_TRACE: the trace's lines logged too.
    log: bool,
}

impl CommandHost<AnimationNodeIndex> for CommandBody<'_, '_, '_> {
    fn parts(&mut self) -> (&mut Carrying, &mut MovementController<AnimationNodeIndex>) {
        (&mut self.performer.carrying, &mut self.walker.controller)
    }

    fn here(&self) -> CoreVec3 {
        self.at.translation.core()
    }

    fn forward(&self) -> CoreVec3 {
        (self.at.rotation * Vec3::Y).core()
    }

    fn posed(&self) -> bool {
        self.performer.blow.is_some() || self.performer.pose.is_some()
    }

    fn strafes(&self) -> bool {
        self.walker.strafe.is_some()
    }

    fn has_clip(&self, row: i32) -> bool {
        self.performer.clips.contains_key(&row)
    }

    fn fly_clip(&self, row: i32) -> Option<carry_out::FlyClip> {
        fly_clip(self.install, self.clip_tree, &*self.performer, row)
    }

    fn step_seconds(&self, world: &paragon_core::World, object: u32, row: i32) -> f32 {
        super::performer::step_seconds(self.install, self.talks, world, object, &*self.performer, row)
    }

    fn stop_left(&self, world: &paragon_core::World, object: u32) -> f32 {
        super::approach::stop_left(
            self.install,
            world,
            object,
            None,
            &*self.walker,
            Some(&*self.performer),
            Some(&*self.player),
        )
    }

    fn use_spot(
        &self,
        grid: &WalkGrid,
        target: &paragon_core::Object,
        user: CoreVec3,
        personal_space: f32,
        eye: f32,
        retry: bool,
    ) -> Option<paragon_core::math::Vec2> {
        let ground = crate::movement::ground::current();
        crate::world::doors::use_spot(
            self.install,
            grid,
            target,
            ground.as_ref(),
            user.glam(),
            personal_space,
            eye,
            retry,
        )
        .map(|spot| spot.core())
    }

    fn jump_spot(
        &self,
        grid: &WalkGrid,
        at: CoreVec3,
        reach: f32,
        reachable: bool,
        probe: &paragon_core::SafeProbe,
    ) -> Option<CoreVec3> {
        crate::movement::walk::safe_spot(grid, at.to_array(), reach, reachable, None, probe).map(CoreVec3::from_array)
    }

    fn sees(&self, ray: Option<paragon_core::SightRay>, target: u32) -> bool {
        let ground = crate::movement::ground::current();
        super::attack::shot_sight(ground.as_ref(), ray, target)
    }

    fn views(&self, world: &paragon_core::World, a: u32, b: u32) -> bool {
        self.ground.is_none_or(|g| g.views(world, a, b))
    }

    fn play_pause(&mut self) {
        let pause = self.performer.pause;
        self.transitions.play(self.player, PAUSE_ROW, pause, BLEND).repeat();
    }

    fn enter_idle(&mut self) {
        // `EnterIdle` 0x00A6ABF0: the pause over the movement tree (0x00A6AC81).
        if let Some(pause) = self
            .transitions
            .enter_idle(self.player, self.performer.pause, MOVE_BLEND)
        {
            pause.repeat();
        }
    }

    fn begin_move(&mut self) {
        self.performer.begin_move(self.walker, self.player, self.transitions);
    }

    fn let_clip_run_out(&mut self) {
        let row = self.transitions.row().unwrap_or(PAUSE_ROW); // 0x006956B8
        super::performer::let_clip_run_out(
            &*self.performer,
            &mut *self.transitions,
            &*self.player,
            &InstallData::new(self.install, None),
            row,
        );
    }

    fn play_looping(&mut self, row: i32) {
        if let Some(&(node, _)) = self.performer.clips.get(&row) {
            self.transitions.play(self.player, row, node, BLEND).repeat();
        }
    }

    fn step_animation(&mut self, world: &mut paragon_core::World, object: u32, now: f32) -> bool {
        let mut body = Body {
            performer: &mut *self.performer,
            player: &mut *self.player,
            transitions: &mut *self.transitions,
            at: &self.at,
            walker: &mut *self.walker,
        };
        step_animation(world, self.install, object, &mut body, now, self.trace, self.log)
    }

    fn sheathing(
        &mut self,
        world: &mut paragon_core::World,
        object: u32,
        command: &CommandData,
        now: f32,
        waited: bool,
    ) {
        sheathing(
            world,
            self.performer,
            self.player,
            self.transitions,
            object,
            command,
            now,
            waited,
        );
    }

    fn fly_played(&mut self, row: i32, seconds: f32, placement: paragon_core::sync::Placement) {
        if let Some(&(node, _)) = self.performer.clips.get(&row) {
            self.transitions.play(self.player, row, node, BLEND);
        }
        // Only a clip with a gob track moves the creature.
        if let Some(tree) = self.clip_tree {
            super::performer::effects::start_motion(
                self.commands,
                self.entity,
                self.install,
                tree,
                &*self.performer,
                row,
                seconds,
                self.at.translation,
                self.walker.orientation,
                Some(placement),
            );
        }
    }

    fn controller_off_at(&mut self, at: f32) {
        self.commands
            .entity(self.entity)
            .insert(super::death::ControllerOffAt(at));
    }

    fn end_commands(&mut self, world: &mut paragon_core::World, object: u32) {
        crate::movement::command_end::apply_ends_of(world, object, self.walker, self.motion.as_deref_mut());
    }

    fn end_manual_placement(&mut self) {
        if let Some(g) = self.ground {
            let height = g.height(self.at.translation.to_array());
            self.at.translation.z = height;
        }
    }

    fn place(&mut self, position: CoreVec3, facing: Option<CoreVec3>) {
        self.at.translation = position.glam();
        if let Some(facing) = facing {
            self.at.rotation = crate::vector::yaw_rotation(facing);
        }
    }

    fn say(&mut self, line: String) {
        self.trace.push(line);
    }

    fn log(&mut self, line: &str) {
        if self.log {
            info!("{line}");
        }
    }

    fn info(&mut self, line: &str) {
        info!("{line}");
    }

    fn debug(&mut self, line: &str) {
        debug!("{line}");
    }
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

use paragon_core::performing::is_animation_active;

/// The running game's commands' sub-actions for a save, derived from the performers when it is taken (no per-frame copy:
/// `Carrying::saved_subactions`): what `capture` asks of an object and its command under way.
pub(crate) fn live_of(
    world: &bevy::ecs::world::World,
) -> impl Fn(u32, &CommandData) -> Option<Vec<paragon_core::Subaction>> + '_ {
    let script = world.get_resource::<ScriptWorld>();
    let now = script.map_or(0.0, creature_clock);
    let mut held = std::collections::HashMap::new();
    for entity in world.iter_entities() {
        if let (Some(object), Some(performer)) = (entity.get::<ScriptObject>(), entity.get::<Performer>()) {
            held.insert(object.0, &performer.carrying);
        }
    }
    move |object, command| {
        if command.kind == paragon_core::EXECUTE_EFFECT {
            return paragon_core::executing_effect_subactions(&script?.0, object); // 0x00743C70, the save's write of the sub-action
        }
        held.get(&object)?.saved_subactions(command, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
