//! Each creature's current command carried out on its entity, step by step (`carry_out`, over core's
//! `paragon_core::game::carry_out::step_commands`, whose rule it is: moves, turns, waits, a conversation begun, a placeable used, a
//! command a load put back resumed, a deathblow begun); and the creature's combat or exploring stance and its being drawn
//! as active.

use super::attack::{ArrowsFrame, Body};
use super::install_data::InstallData;
use super::performer::{BLEND, MOVE_BLEND, Performer, combat_moves::play_overlay_animation, weapons::sheathing};
use super::{ScriptCache, ScriptObject, ScriptTrace, ScriptWorld, creature_clock, with_world_functions};
use crate::creature::clipset::{ClipSet, PAUSE_ROW};
use crate::vector::{ToCore, ToGlam};
use bevy::animation::graph::AnimationNodeIndex;
use bevy::prelude::*;
use paragon_core::ai::movement::movement_controller::MovementController;
use paragon_core::ai::pathfinding::grid::WalkGrid;
use paragon_core::game::carry_out::{self, Carrying, CommandHost, StepCx, step_commands};
use paragon_core::game::commands::CommandData;
use paragon_core::math::Vec3 as CoreVec3;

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

/// The movement controllers the script world stopped hard (`World::hard_stops`: `MovementController::HardStop` 0x00A63AF0,
/// which `GameModeLoading::PlaceParty` 0x006C73C0 runs on each creature of the party pool at 0x006C74C9): idle at once, no
/// stop clip (`performer::hard_stop`). A creature with no walker here (not drawn) has no controller to stop.
pub(super) fn hard_stops(
    mut commands: Commands,
    mut world: ResMut<ScriptWorld>,
    mut creatures: Query<(Entity, &ScriptObject, &mut Performer, &mut crate::world::level::Walker)>,
) {
    if world.0.hard_stops.is_empty() {
        return;
    }
    let asked = std::mem::take(&mut world.0.hard_stops);
    for (entity, object, _, mut walker) in &mut creatures {
        if asked.contains(&object.0) {
            super::performer::stops::hard_stop(&mut commands, entity, &mut walker);
        }
    }
}

/// The movement paths the script world set up (`World::movement_path_setups`: `CCCreature::SetupMovementPath` 0x006A2A40, from
/// `CCCreature::SetLocation` 0x006B6BC0): the walker takes the model level read then (0x006A2AB5). A creature with no walker
/// here has no movement controller to set up (`Movement` null, 0x006A2A4E).
pub(super) fn setup_movement_paths(
    mut world: ResMut<ScriptWorld>,
    mut creatures: Query<(&ScriptObject, &mut crate::world::level::Walker)>,
) {
    if world.0.movement_path_setups.is_empty() {
        return;
    }
    let asked = std::mem::take(&mut world.0.movement_path_setups);
    for (object, mut walker) in &mut creatures {
        if let Some(&(_, level)) = asked.iter().rev().find(|(id, _)| *id == object.0) {
            walker.model_lod = level;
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
    mut replays: MessageWriter<super::performer::play_rows::ReplayRow>,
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
        let unsheathed = paragon_core::world::creature::drawn_weapons::weapons_drawn(o);
        let template_drawn = o
            .state
            .get(paragon_core::world::creature::drawn_weapons::TEMPLATE_DRAWN)
            .copied()
            .unwrap_or(0)
            != 0;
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
        // (`World::combat_changes`), taken here at the creature's turn. The enter's command core queued already, inside the
        // call (`carry_out::enter_combat_commands`, #521); its overlay and trees are taken here from what the enter saw then.
        let mut changes = Vec::new();
        world.0.combat_changes.retain(|&(c, v, entered)| {
            if c == object.0 {
                changes.push((v, entered));
            }
            c != object.0
        });
        for (value, entered) in changes {
            // The draw is the enter's, run for the value 1 alone, as IsInCombat (0x006A2580) reads it.
            let fighting = value == 1;
            let Some(o) = world.0.get(object.0) else { break };
            let seen = carry_out::CombatSeen {
                humanoid: entered.map_or(humanoid, |e| e.humanoid),
                weapons_drawn: paragon_core::world::creature::drawn_weapons::weapons_drawn(o), // CALL 0x006ABA79, 0x006ABC41
                has_current: entered.map_or(o.current.is_some(), |e| e.had_current),
                moving: mover_moving,
                kept: template_drawn,
            };
            // `CCObject::IsAnimationActive` (0x00694E20): the row's clip has weight, as the playing animation or the overlay under way.
            let playing = Some(transitions.row()); // GetPlayingAnimation 0x006956B8: the recorded +0x13C
            let drawing = performer.drawing;
            let active = |row: i32| is_animation_active(playing, drawing, row, now); // CALL 0x006ABC5B, 0x006ABC6C
            let change = if fighting {
                carry_out::enter_combat(seen, active) // CALL 0x006AE0B9
            } else {
                carry_out::leave_combat(seen, active) // CALL 0x006AE0C0
            };
            match change.draw {
                // The enter's row 100 or draw: queued by core inside SetCombatState (`entered`).
                carry_out::Draw::Animation(_) | carry_out::Draw::Sheathing if entered.is_some() => {}
                carry_out::Draw::Animation(row) => {
                    // Override -1: commands.gda's row of the PlayAnimation (14), read through the install's data (0x0073CD10).
                    let data = install.as_ref().map(|i| InstallData::new(&i.0, None));
                    let mut f = paragon_core::scripting::commands::Functions::new(&mut world.0);
                    f.data = data.as_ref().map(|d| d as &dyn paragon_core::world::game::Data);
                    let command = if row == carry_out::ENTER {
                        carry_out::enter_command()
                    } else {
                        carry_out::exit_command()
                    };
                    paragon_core::game::commands::queue::queue_new_command(&mut f, object.0, command, -1, true); // CALL 0x006ABBC9, 0x006ABD8C
                }
                carry_out::Draw::Overlay(row) => {
                    // `PlayOverlayAnimation(row, 0, 3.0)` alone (0x006ABB30's call, 0x006ABC85's): the trees are `change.trees`.
                    let draw = row == carry_out::OVERLAY_DRAW;
                    play_overlay_animation(&world.0, &mut performer, &mut player, object.0, draw, now); // CALL 0x006ABC89
                }
                carry_out::Draw::Sheathing => {
                    // The delay's `rand()` (0x006ABAB2) is the C runtime's shared stream; the queue at the back with override 0
                    // clears nothing (0x006ABB0F).
                    let command = carry_out::sheathing_command(fighting, || world.0.random.crt_rand());
                    world.0.add_command(object.0, command);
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
        let current = Some(transitions.row()); // SetCombatTrees reads +0x13C at 0x006A80FF
        let file_of = |performer: &Performer, row: i32| {
            install
                .as_ref()
                .zip(clip_tree)
                .and_then(|(i, tree)| super::performer::clips::row_file(&i.0, tree, performer, row))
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
                |set, row| super::performer::clips::tree_file(&i.0, tree, set, row),
            );
        }
        performer.clips.set_combat_flag(fighting);
        let after = current.and_then(|row| file_of(&performer, row));
        // The root tree name of the animation playing, before and after (0x006A82DA), for the pause row as for any other: its
        // clip is that of the first tree of the list that has it.
        let replay = current.filter(|_| {
            trees_touched && paragon_core::game::performing::combat_trees_replay(before.as_deref(), after.as_deref()) // SetWeaponState's call of SetCombatTrees, 0x007A5020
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
                    std::time::Duration::from_secs_f32(1.0 / paragon_core::game::performing::COMBAT_TREES_REPLAY_BLEND);
                transitions.play(&mut player, PAUSE_ROW, to.pause, blend).repeat();
                // The replay is `CCCreature::Play(anim, 1.0, 2.5, 1)` (0x006A8301), which lets go of the pair (0x006AA820).
                paragon_core::animation::sync_align::after_play(&mut world.0, object.0, PAUSE_ROW, true);
            }
            Some(row) => {
                replays.write(super::performer::play_rows::ReplayRow { object: object.0, row });
            }
            None => {}
        }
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
        // once its fade is over: `paragon_core::world::objects::scene::drawn`), or hidden by its room, it is not drawn; its scripts and AI run on.
        let wanted = if paragon_core::world::objects::scene::drawn(&world.0, object.0)
            && paragon_core::world::creature::room_visibility::shown_in_its_room(&world.0, &rooms, object.0)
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
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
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
            ArrowsFrame {
                ground: ground.as_deref(),
                now,
                world: &mut world,
                install: &install.0,
                talks: talks.as_deref(),
                trace: &mut trace_lines,
                log: trace,
                shots: &mut shots,
                arrows: &mut arrows,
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
                .movement_tick(&mut walker.controller, paragon_core::ai::movement::controller_ms(dt))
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
/// out: its update's command step (`CCObject::StepCommands` 0x0073D320, `paragon_core::game::carry_out::step_commands`, the last call
/// of `CCCreature::Update`), after the step's head has ended a finished success (`paragon_core::scripting::events::end_finished_command`, in the
/// turn). The step's rule is core's; this gives it the creature's components ([`CommandBody`]), an attack's and a use's
/// questions of the body answered within it. Then the projectiles the uses launched are made, the root motions the attacks
/// asked for are put on their creatures, and the clips the interactions asked for on their partners.
pub(crate) fn carry_out(
    mut commands: Commands,
    time: Res<Time>,
    mut grid: Option<ResMut<crate::movement::walk::Grid>>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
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
        Option<&AnimationGraphHandle>,
        Option<&crate::world::level::ClipRest>,
    )>,
    mut trace_lines: ResMut<ScriptTrace>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut projectile_sounds: MessageWriter<crate::audio::creature_sound::ProjectileSound>,
    mut arrows_seen: MessageWriter<crate::render::arrows::ArrowSeen>,
    pass: Res<super::world_pass::PassCreature>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    mut making: super::abilities::ProjectileMaking,
) {
    let now = creature_clock(&world);
    // RequestPath lifts and puts back a mover's stamp in place (`paragon_core::ai::move_update::request_path`): not a change the
    // grid's other readers are told of, as the stamps' own sync's are not (`creature_stamps::sync`).
    let mut grid = grid.as_mut().map(|g| g.bypass_change_detection());
    let log = super::script_trace();
    let frame_ms = time.delta_secs() * paragon_core::ai::ai_slice::MS_PER_SECOND;
    let area = super::route::Area::new(&install.0);
    let scene = area.scene();
    let mut shots = Vec::new();
    let mut arrows = Vec::new();
    let mut motions = Vec::new();
    let mut launched = Vec::new();
    // A deathblow about to start reads its target's figure (`Commands::DeathblowStart` 0x00745E10: the target's appearance and
    // its playing animation, `GetPlayingAnimation` 0x006956B0), another creature's components: read here, before the turn's
    // own are borrowed. The command at the queue's head is the one the step starts: no script runs between here and the start.
    let blow_target = world
        .0
        .get(pass.id)
        .and_then(|o| o.commands.front())
        .filter(|c| c.kind == paragon_core::game::commands::DEATHBLOW)
        .and_then(|c| c.objects.first().copied())
        .and_then(|target| {
            let found = creatures.iter().find(|c| c.1.0 == target)?;
            Some(TargetFigure {
                object: target,
                look: found.9.map(|tree| tree.appearance),
                playing: found.4.row(),
            })
        });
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
            graph,
            rest,
        )) = item
        else {
            continue;
        };
        let object = object.0;
        // Its milliseconds are those since its last update (ObjectTimer +8, 0x006FA1D0).
        let update_ms = world.0.update_ms(object, frame_ms);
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
            graphs: &mut graphs,
            clip_assets: &mut clip_assets,
            figure: graph.zip(rest),
            blow_target,
            motions: &mut motions,
            shots: &mut shots,
            arrows: &mut arrows,
            launched: &mut launched,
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
            step_commands(&mut cx, &mut host);
        });
    }
    // The projectiles the uses launched, made and set flying.
    for (caster, projectile) in launched {
        making.make(&mut commands, &install.0, &mut shots, caster, projectile);
    }
    // The root motions the attacks asked for: a swing's lunge, a side turn attack's placement.
    for ask in motions {
        let object = ask.object();
        if let super::attack::MotionAsk::PartnerClip {
            row,
            blend,
            looping,
            placement,
            ..
        } = ask
        {
            if let Some((entity, _, performer, mut player, mut transitions, at, walker, _, _, tree, ..)) =
                creatures.iter_mut().find(|(_, o, ..)| o.0 == object)
                && let Some((node, length)) = performer.clips.get(&row).copied()
            {
                let fade = std::time::Duration::from_secs_f32(blend.seconds(length));
                let played = transitions.play(&mut player, row, node, fade);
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
        let Some((entity, _, performer, _, _, at, walker, _, _, tree, ..)) =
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
                        paragon_core::game::combat::attack::swing::LUNGE_MS,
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
struct CommandBody<'a, 'w, 's, 'c> {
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
    talks: Option<&'a crate::conversation::dialogue::talks::Talks>,
    ground: Option<&'a crate::movement::ground::Ground>,
    trace: &'a mut ScriptTrace,
    /// PARAGON_SCRIPT_TRACE: the trace's lines logged too.
    log: bool,
    /// What a clip not fetched with the creature's is made with ([`CommandHost::fetch_clips`]): the animation graphs, the
    /// clip assets, and the figure's own graph and rest pose, where it has them.
    graphs: &'a mut Assets<AnimationGraph>,
    clip_assets: &'a mut crate::audio::creature_sound::NamedClips<'c>,
    figure: Option<(&'a AnimationGraphHandle, &'a crate::world::level::ClipRest)>,
    /// The target of the deathblow at its queue's head, as its figure shows it.
    blow_target: Option<TargetFigure>,
    /// What the step asks of another creature's body, done once the turn's own components are let go: an interaction's
    /// clip on its partner.
    motions: &'a mut Vec<super::attack::MotionAsk>,
    /// The projectiles' sounds and the arrows of the frame (an attack's shot), written once the creatures are done.
    shots: &'a mut Vec<crate::audio::creature_sound::ProjectileSound>,
    arrows: &'a mut Vec<crate::render::arrows::ArrowSeen>,
    /// The projectiles the uses launched, made once the turn's components are let go.
    launched: &'a mut Vec<(Entity, paragon_core::game::cast::use_ability::Launched)>,
}

/// The carriers' shared host (abilities.rs's `Host`) over a creature's components as the command step's host holds them,
/// `own` what one carrier's own questions need beside, handed to `run`.
macro_rules! carrier_host {
    ($body:ident, $grid:expr, $now:expr, $ms:expr, $own:expr, $run:expr) => {{
        let own = $own;
        let mut caster = super::abilities::Caster {
            at: &$body.at,
            tree: $body.clip_tree.copied(),
            walker: &mut *$body.walker,
            performer: Some(&mut *$body.performer),
            player: Some(&mut *$body.player),
            transitions: Some(&mut *$body.transitions),
        };
        let mut host = super::abilities::Host {
            ground: $body.ground,
            now: $now,
            ms: $ms,
            grid: $grid,
            install: $body.install,
            talks: $body.talks,
            trace: &mut *$body.trace,
            log: $body.log,
            body: &mut caster,
            own,
        };
        ($run)(&mut host);
    }};
}

/// A deathblow's target as its figure shows it when the attacker's turn begins: its apr_base row and the animation it plays.
#[derive(Clone, Copy)]
struct TargetFigure {
    object: u32,
    look: Option<i32>,
    playing: i32,
}

impl CommandHost<AnimationNodeIndex> for CommandBody<'_, '_, '_, '_> {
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
        self.performer.pose.is_some()
    }

    fn strafes(&self) -> bool {
        self.walker.strafe.is_some()
    }

    fn table_speed(&self, in_combat: bool) -> f32 {
        self.walker.table_speed(in_combat)
    }

    fn has_clip(&self, row: i32) -> bool {
        self.performer.clips.contains_key(&row)
    }

    fn fly_clip(&self, row: i32) -> Option<carry_out::FlyClip> {
        fly_clip(self.install, self.clip_tree, &*self.performer, row)
    }

    fn step_seconds(&self, world: &paragon_core::world::World, object: u32, row: i32) -> f32 {
        super::performer::stepping::step_seconds(self.install, self.talks, world, object, &*self.performer, row)
    }

    fn clip_seconds(&self, row: i32) -> Option<f32> {
        super::performer::stepping::own_clip_seconds(self.install, &*self.performer, row)
    }

    fn played_clip_seconds(&self, row: i32) -> Option<f32> {
        self.performer.clips.get(&row).map(|&(_, seconds)| seconds)
    }

    fn playing_row(&self) -> i32 {
        self.transitions.row()
    }

    fn stop_left(&self, world: &paragon_core::world::World, object: u32) -> f32 {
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
        target: &paragon_core::world::state::object::Object,
        user: CoreVec3,
        personal_space: f32,
        eye: f32,
        retry: bool,
        probe: &paragon_core::world::placement::SafeProbe,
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
            probe,
        )
        .map(|spot| spot.core())
    }

    fn jump_spot(
        &self,
        grid: &WalkGrid,
        at: CoreVec3,
        reach: f32,
        reachable: bool,
        probe: &paragon_core::world::placement::SafeProbe,
    ) -> Option<CoreVec3> {
        crate::movement::walk::safe_location::safe_spot(grid, at.to_array(), reach, reachable, None, probe)
            .map(CoreVec3::from_array)
    }

    fn sees(&self, ray: Option<paragon_core::game::combat::attack::line_of_sight::SightRay>, target: u32) -> bool {
        let ground = crate::movement::ground::current();
        super::attack::shot_sight(ground.as_ref(), ray, target)
    }

    fn views(&self, world: &paragon_core::world::World, a: u32, b: u32) -> bool {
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

    fn set_weapon_state(&mut self, world: &mut paragon_core::world::World, object: u32, mode: i32, now: f32) {
        super::performer::weapons::set_weapon_state(world, self.performer, self.player, object, mode, now);
    }

    fn let_clip_run_out(&mut self, row: Option<i32>) {
        let row = row.unwrap_or_else(|| self.transitions.row()); // 0x006956B8
        super::performer::stepping::let_clip_run_out(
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

    fn play_row(&mut self, row: i32, blend: paragon_core::game::commands::animation::Blend, looping: bool) {
        super::performer::stepping::play_row(self.performer, self.transitions, self.player, row, blend, looping);
    }

    fn clip_placed(&mut self, row: i32, seconds: f32, placement: paragon_core::game::sync::Placement) {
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

    fn play_on_partner(
        &mut self,
        partner: u32,
        row: i32,
        blend: paragon_core::game::commands::animation::Blend,
        looping: bool,
        placement: Option<paragon_core::game::sync::Placement>,
    ) {
        self.motions.push(super::attack::MotionAsk::PartnerClip {
            object: partner,
            row,
            blend,
            looping,
            placement,
        });
    }

    fn fetch_clips(&mut self, row: i32) {
        /// The most rows of a chain made ready: a clip and what it hands on to, as far as core's `death_chain_lengths` walks.
        const CHAIN_ROWS: usize = 6;
        let (Some((graph, rest)), Some(tree)) = (self.figure, self.clip_tree) else {
            return;
        };
        let data = InstallData::new(self.install, None);
        let mut at = row;
        for _ in 0..CHAIN_ROWS {
            super::performer::clips::load_row(
                self.install,
                self.graphs,
                self.clip_assets,
                graph,
                rest,
                tree,
                self.performer,
                at,
            );
            at = paragon_core::game::performing::row_transition(&data, at);
            if at <= 0 {
                break;
            }
        }
    }

    fn deathblow_figures(&self, target: u32) -> carry_out::DeathblowFigures {
        let seen = self.blow_target.filter(|figure| figure.object == target);
        carry_out::DeathblowFigures {
            // The gore option taken as on (the game's default; its byte, 0x00838210, is not identified).
            gore: true,
            built_wield: self.performer.wield,
            attacker_look: self.clip_tree.map(|tree| tree.appearance),
            target_look: seen.and_then(|figure| figure.look),
            target_playing: seen.map(|figure| figure.playing),
        }
    }

    fn random(&mut self) -> u32 {
        self.performer.random()
    }

    fn sheathing(
        &mut self,
        world: &mut paragon_core::world::World,
        object: u32,
        command: &CommandData,
        now: f32,
    ) -> Option<f32> {
        sheathing(
            world,
            self.performer,
            self.player,
            self.transitions,
            object,
            command,
            now,
        )
    }

    fn controller_off_at(&mut self, at: f32) {
        self.commands
            .entity(self.entity)
            .insert(super::death::ControllerOffAt(at));
    }

    fn end_commands(&mut self, world: &mut paragon_core::world::World, object: u32) {
        crate::movement::command_end::apply_ends_of(world, object, self.walker, self.motion.as_deref_mut());
    }

    fn pause_at_end(&mut self) {
        Body {
            performer: &mut *self.performer,
            player: &mut *self.player,
            transitions: &mut *self.transitions,
            walker: &mut *self.walker,
        }
        .stand_blended(super::attack::PAUSE_ROW);
    }

    fn attacking(
        &mut self,
        grid: Option<&mut WalkGrid>,
        now: f32,
        ms: f32,
        run: &mut dyn FnMut(&mut dyn paragon_core::game::swing::carry_out::AttackHost),
    ) {
        let own = super::attack::Shown {
            shots: &mut *self.shots,
            arrows: &mut *self.arrows,
            motions: &mut *self.motions,
        };
        carrier_host!(self, grid, now, ms, own, |host: &mut super::abilities::Host<
            '_,
            '_,
            super::attack::Shown<'_>,
        >| run(host));
    }

    fn using(
        &mut self,
        grid: Option<&mut WalkGrid>,
        now: f32,
        ms: f32,
        run: &mut dyn FnMut(&mut dyn paragon_core::game::cast::use_ability::UseHost),
    ) {
        carrier_host!(self, grid, now, ms, (), |host: &mut super::abilities::Host<
            '_,
            '_,
            (),
        >| run(host));
    }

    fn launched(&mut self, projectile: paragon_core::game::cast::use_ability::Launched) {
        self.launched.push((self.entity, projectile));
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
    let file =
        clip_tree.and_then(|tree| super::performer::clips::row_file(install, tree, performer, row).map(|(f, _)| f));
    let event = |id: u32| {
        file.as_deref()
            .and_then(|f| super::performer::clips::clip_event_ms(install, f, id))
            .unwrap_or(NO_EVENT)
    };
    Some(carry_out::FlyClip {
        collision_ms: event(COLLISION_OFF_EVENT),
        impact_ms: event(IMPACT_EVENT),
        length_ms: (seconds * paragon_core::ai::ai_slice::MS_PER_SECOND) as i32,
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

use paragon_core::game::performing::is_animation_active;

/// The sub-actions a save takes of an object's command under way where the list alone does not say them: an
/// ExecuteEffect's pose, made of the effect shown (`executing_effect_subactions`); every other command's are its list's.
pub(crate) fn live_of(
    world: &bevy::ecs::world::World,
) -> impl Fn(u32, &CommandData) -> Option<Vec<paragon_core::game::commands::Subaction>> + '_ {
    let script = world.get_resource::<ScriptWorld>();
    move |object, command| {
        if command.kind != paragon_core::game::commands::EXECUTE_EFFECT {
            return None;
        }
        paragon_core::game::effects::animation::executing_effect_subactions(&script?.0, object) // 0x00743C70, the save's write of the sub-action
    }
}
