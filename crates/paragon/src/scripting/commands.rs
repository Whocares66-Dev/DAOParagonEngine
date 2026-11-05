//! Each creature's current command carried out on its entity, step by step (`carry_out`): moves, turns, waits, a
//! conversation begun, a placeable used, a command a load put back resumed; and the creature's combat or exploring
//! stance and its being drawn as active.

use super::approach::Approach;
use super::attack::{AttackState, Attacking, Body, TIMEOUT, approach_timeout, fighting};
use super::install_data::InstallData;
use super::interact;
use super::move_update;
use super::performer::effects::{execute_effect_subaction, executing_effect};
use super::performer::{BLEND, MOVE_BLEND, Performer, overlay_stance, run_flag, runs, sheathing, step_animation};
use super::route::{Searching, Then, mover_of, step_search};
use super::{FAILED, ScriptCache, ScriptObject, ScriptTrace, ScriptWorld, creature_clock, with_functions};
use crate::creature::clipset::ClipSet;
use bevy::prelude::*;
use paragon_script::{
    ATTACK, CommandData, FLY, INTERACT, JUMP_TO_LOCATION, JUMP_TO_OBJECT, MOVE_TO_LOCATION, MOVE_TO_OBJECT,
    MOVE_TO_POINTS, PLAY_ANIMATION, PlayingAnimation, SHEATHING, START_CONVERSATION, SUCCESSFUL, SWITCH_WEAPON_SETS,
    TURN, USE_ABILITY, USE_OBJECT, WAIT,
};

/// anim_combat 100 `enter`, a non-humanoid's start of combat.
const ENTER: i32 = 100;

/// A creature in combat (its combat state set) stands and moves as its combat trees have it: their
/// pause its idle, their run its move at the appearance's Game_CbtSpeed (the engine's combat
/// movement, apr_base); out of combat its exploring pause and walk again. An idle creature takes up
/// the new idle at once; one under way keeps its clip until its command ends. The hero's walk cycle
/// and pause are walk.rs's (its Walker's), swapped the same way.
pub(super) fn stance(
    mut commands: Commands,
    mut world: ResMut<ScriptWorld>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Performer,
        &mut crate::world::level::Walker,
        &mut AnimationPlayer,
        &mut ClipSet,
        Has<crate::conversation::cutscene::Acting>,
    )>,
    weapons: crate::creature::figure::Figured<&crate::world::level::Weapons>,
) {
    let now = creature_clock(&world);
    for (entity, object, mut performer, mut walker, mut player, mut transitions, acting) in &mut creatures {
        let weapons = weapons.of(entity);
        // Its weapons where its drawn state says (Sheathing, sub-action 48: commands.md), at once, as
        // a change the scripts make without the command moves them (the draw and the sheathing
        // clips are `sheathing`'s: it keeps `performer.drawn` as the state it sets).
        let drawn = world
            .0
            .get(object.0)
            .is_some_and(|o| o.state.get("weapons_unsheathed").copied().unwrap_or(0) != 0);
        if drawn != performer.drawn {
            performer.drawn = drawn;
            // A cut that acts the creature hangs them itself (cutscene.rs `drive_weapons`), and hangs them by this state when
            // it lets go.
            for w in weapons.iter().flat_map(|w| &w.0).filter(|_| !acting) {
                let (node, at) = if drawn {
                    w.drawn.unwrap_or(w.sheathed)
                } else {
                    w.sheathed
                };
                commands.entity(w.holder).insert((ChildOf(node), at));
            }
        }
        let Some(o) = world.0.get(object.0) else { continue };
        // The dead change no stance: their clips are `die`'s (Die, then Dead), which a pause of the exploring idle, played
        // as combat ended with the death, cut after 36 ms to 80 ms (#139), and no Sheathing is queued for them.
        if world.0.creature_dead(object.0) {
            continue;
        }
        // The draw is SetCombatState's enter, run for the value 1 alone (0x006AE0A0), as IsInCombat (0x006A2580) reads it.
        let fighting = o.state.get("combat_state").copied().unwrap_or(0) == 1;
        let unsheathed = o.state.get("weapons_unsheathed").copied().unwrap_or(0) != 0;
        let template_drawn = o.state.get("weapons_drawn").copied().unwrap_or(0) != 0;
        if !performer.stance_known {
            // The creature's load: 0x006BDC70 calls 0x006A7F30(combat state == 1), and a WeaponsDrawn instance's load
            // (0x006C04C0 -> 0x006A8580(1, 0)) 0x006A7F30(1).
            performer.stance_known = true;
            performer.stance_wanted =
                o.state.get("combat_state").copied().unwrap_or(0) == 1 || (template_drawn && unsheathed);
        }
        // A humanoid (IsHumanoid: the draw and sheathe are its alone, DAOLib dev/ANIMATION.md), or one drawn
        // with weapon models, which only humanoids carry.
        let humanoid = o.state.get("humanoid").copied().unwrap_or(0) != 0 || weapons.is_some();
        let free = o.current.is_none() && o.commands.is_empty();
        let moving = performer.moving;
        let idle = o.current.is_none() && !moving && performer.until.is_none() && performer.attack.is_none();
        let edge = fighting != performer.combat_seen;
        performer.combat_seen = fighting;
        if edge && fighting {
            // CCCreature::SetCombatState's enter (0x006ABA40) calls 0x006A7F30(1) on every path.
            performer.stance_wanted = true;
        } else if edge && (!humanoid || !unsheathed) {
            // Its leave (0x006ABBF0): a non-humanoid or a sheathed creature calls 0x006A7F30(0) at once.
            performer.stance_wanted = false;
        }
        // A non-humanoid entering combat with no command under way plays row 100 `enter` (0x006ABA40): a PlayAnimation put
        // in front, static, with no add behaviour of its own (override -1), which holds it a clip's length before its first
        // attack (the wolf's 0.75 s in vanilla). A humanoid's draw is the Sheathing below.
        if edge && fighting && !humanoid && o.current.is_none() {
            let enter = CommandData {
                kind: PLAY_ANIMATION,
                ints: vec![ENTER, 1, 0, 1],
                is_static: true,
                ..CommandData::default()
            };
            paragon_script::queue_command_front(&mut world.0, object.0, enter, -1);
        }
        // A humanoid leaving combat with WeaponsDrawn set does nothing (0x006ABBF0): its weapons and trees stay.
        let kept = edge && !fighting && humanoid && template_drawn;
        if edge && humanoid && !kept {
            // Drawn on entering combat, sheathed on leaving it, as CCCreature::SetCombatState's enter
            // and leave (0x006ABA40, 0x006ABBF0) do it for a humanoid (lib-agent-2, 2026-10-18): a
            // Sheathing command queued, a draw only when it has no command (an attack draws at its
            // swing, `use_abilities`'s), a sheathe behind whatever it has. One under way (whose upper
            // body plays the overlay instead, no command) changes its drawn state at once. The trees follow the
            // clips: a standing sheathe's row 101 (`sheathing`) and a moving one's 109 at its end (`move_weapons`)
            // call 0x006A7F30(0), not this leave.
            if moving {
                overlay_stance(&mut world.0, &mut performer, &mut player, object.0, fighting, now);
            } else if free || !fighting {
                // The command's delay: a draw's 0 to 99 ms, a sheathing's 1000 to 2999 ms (0x006ABA40,
                // 0x006ABBF0).
                let delay = if fighting {
                    performer.random() % 100
                } else {
                    1000 + performer.random() % 2000
                };
                world.0.add_command(
                    object.0,
                    CommandData {
                        kind: SHEATHING,
                        ints: vec![i32::from(fighting), delay as i32],
                        ..CommandData::default()
                    },
                );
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
        performer.clips.set_combat_trees(fighting);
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
        if idle {
            transitions.play(&mut player, to.pause, BLEND).repeat();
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
    )>,
) {
    // Every frame: a cut's ChangeVisibility (CutHidden) comes and goes without the world changing.
    for (object, mut visibility, cut_hidden, shot_hidden) in &mut objects {
        // An object in a room the party has never seen is not drawn (rooms.rs); its scripts and AI run on. Nor is one
        // out of the scene (the band pass's show distance, or a deactivation, `SetActive` 0x00698CD0 hiding it as the pass
        // does, once its fade is over: `paragon_script::drawn`).
        let wanted = if paragon_script::drawn(&world.0, object.0)
            && !rooms.hidden.contains(&object.0)
            && !cut_hidden
            && !shot_hidden
        {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != wanted {
            *visibility = wanted;
        }
    }
}

/// Each creature's current command carried out: finished when its last step is done (`World::complete`: a success
/// ends at the next frame's step head, `paragon_script::end_finished_commands` from `run_scripts`, a failure at once),
/// begun when there is one and nothing under way or finished.
#[allow(clippy::too_many_arguments)]
pub(crate) fn carry_out(
    time: Res<Time>,
    grid: Option<Res<crate::movement::walk::Grid>>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &mut Transform,
        &mut crate::world::level::Walker,
    )>,
    mut trace_lines: ResMut<ScriptTrace>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut projectile_sounds: MessageWriter<crate::audio::creature_sound::ProjectileSound>,
    mut arrows_seen: MessageWriter<crate::render::arrows::ArrowSeen>,
) {
    let now = creature_clock(&world);
    let trace = std::env::var_os("PARAGON_SCRIPT_TRACE").is_some();
    let mut shots = Vec::new();
    let mut arrows = Vec::new();
    for (object, mut performer, mut player, mut transitions, mut at, mut walker) in &mut creatures {
        // sf-creatures: the dead do nothing (their death is `die`'s); nor do a conversation's
        // participants (World.frozen), whose update the engine skips in dialogue mode, nor anyone in a
        // held world (a cutscene: World::update_held).
        if world.0.creature_dead(object.0) || world.0.update_held(object.0) {
            continue;
        }
        // The creature's movement tick (CCCreature::vfunction69 0x006BB890, the living's): its blocked state counted down in
        // the frame's ms; a wait for a creature in its way with time left drops a walk under way (0x006A2A20: the path's
        // data zeroed, the movement state 0), the creature standing where it is, its goal kept for the search after.
        if performer.blocked.tick((time.delta_secs() * 1000.0).round() as i32) && walker.next < walker.path.len() {
            // A move keeps its goal for the search after; an approach (an attack's, an ability's) keeps its own.
            if performer.moving {
                performer.held = walker.path.last().copied();
            }
            trace_lines.push(format!(
                "{now:.2} s: object {} waits for a creature in its way",
                object.0
            ));
            walker.stop(true);
            let pause = performer.pause;
            transitions.play(&mut player, pause, BLEND).repeat();
        }
        // In a deathblow's Cast, or an effect's pose: nothing else is done until it ends.
        if performer.blow.is_some() || performer.pose.is_some() {
            continue;
        }
        // S5: an attack under way goes on.
        if performer.attack.is_some() {
            let mut attack = Attacking {
                ground: ground.as_deref(),
                now,
                ms: time.delta_secs() * 1000.0,
                grid: grid.as_deref(),
                world: &mut world,
                install: &install.0,
                cache: &mut cache,
                talks: talks.as_deref(),
                trace: &mut trace_lines,
                log: trace,
                shots: &mut shots,
                arrows: &mut arrows,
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
                walker.stop(true);
                walker.turning = None;
                if world.0.get(object.0).is_some_and(|o| o.current.is_none()) {
                    let pause = performer.pause;
                    transitions.play(&mut player, pause, BLEND).repeat();
                }
            } else if st.playing() {
                let mut body = Body {
                    performer: &mut performer,
                    player: &mut player,
                    transitions: &mut transitions,
                    at: &at,
                    walker: &mut walker,
                };
                if interact::tick(&mut world, &install.0, object.0, &mut body, now, &mut trace_lines) {
                    interact::finish(&mut world, object.0, &mut at, ground.as_deref(), true);
                }
                continue;
            } else if !performer.moving && performer.searching.is_none() {
                interact::after_walk(&mut world, object.0, &mut performer, &mut walker, at.translation);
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
            performer.moving = false;
            performer.until = None;
            performer.animation = None;
            performer.start_at = None;
            performer.searching = None;
            performer.using = None;
            performer.talking = None;
            performer.held = None;
            walker.turning = None;
            performer.goal = None;
            walker.stop(true);
            // An ability in its place plays its own clips (`use_abilities`: its approach's walk or stand, then its conjure or
            // cast), which may have begun this frame already: a pause here would take the cast clip's place (Wynne's Arcane
            // Bolt ordered over her AI's Wait played Cast Direct end 290 and never Cast Direct 246).
            if current == Some(None) {
                let pause = performer.pause;
                transitions.play(&mut player, pause, BLEND).repeat();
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
                grid.as_deref(),
                object.0,
                &mut body,
                now,
            );
            continue;
        }
        // #34: a move to a location retargeted in place (the party follow's each 0.5 s, a click's
        // on a move under way): the same command, its way found again from where it is, run or
        // walked as it now says; none found, it fails as a move with no way does.
        // A walker waiting for a creature in its way takes no new goal until the wait is out: the move update answers 0 at
        // its head in state 4, flag 3 or not (0x007A9190).
        if performer.moving
            && !matches!(performer.blocked, paragon_script::in_way::Blocked::Waiting(_))
            && let Some(goal) = performer.goal
            && let Some(to) = world.0.get(object.0).and_then(|o| {
                o.current
                    .as_ref()
                    .filter(|c| c.kind == MOVE_TO_LOCATION)
                    .and_then(|c| c.location)
            })
            && Vec3::from_array(to.position).truncate().distance(goal.truncate()) > 0.01
        {
            let to = Vec3::from_array(to.position);
            performer.goal = Some(to);
            performer.deadline = None;
            // Run or walk is decided again on the new path (`step_search`'s Move, #277).
            let id = world.0.get(object.0).and_then(|o| o.current.as_ref()).map(|c| c.id);
            // The follow writes the move's vectors 0 and 1 and its flags 3, 1 and 6 itself (DAOLib dev/PARTY.md:226, "What
            // the move does with it"), and the move update on flag 3 stops the walker (0x006A9430, its walker data zeroed,
            // the movement state not set to stopping: 0x00A63AC0), frees its search (MovementPath's Free 0x00A625B0;
            // 0x00A62890 puts a new empty path object at MovementPath +0x14) and asks RequestPath afresh (0x007A9240): a new
            // search, call 1 in this update. Its straight walk (Direct, before the driver) answers 1 at once, so a
            // re-follow over open ground walks on now; a search whose answer is not due (the setup's 4, DAOLib
            // dev/PATHFINDING.md "Every walk's search, its answers and a retarget") holds it 1 or 2 updates
            // ([`step_search`]). Meanwhile the engine steers nothing; here the walker goes on along its old path rather
            // than dropping to a stand and an idle blend for those updates (inferred: whether the cycle plays in place
            // is not read; the follower is not made to stop visibly).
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
                grid.as_deref(),
                object.0,
                &mut body,
                now,
            );
            continue;
        }
        // Out of a move, no standing is counted: the next move's count starts from nothing.
        if !performer.moving {
            performer.stall = paragon_script::Stall::default();
            performer.follow = None;
        }
        // A move is done when its path is walked and the creature has stopped.
        if performer.moving {
            if performer.deadline.is_some_and(|t| now >= t) {
                performer.deadline = None;
                performer.moving = false;
                performer.goal = None;
                walker.stop(true);
                world.0.complete(object.0, TIMEOUT);
                let pause = performer.pause;
                transitions.play(&mut player, pause, BLEND).repeat();
                trace_lines.push(format!("{now:.2} s: object {} times out", object.0));
                continue;
            }
            // A walk to a creature (ApproachRanged 0x007AA200, later runs): the target tested valid, else -7; the goal chosen
            // again where it has moved (ApproachGoalMoved 0x007A50F0, SetApproachGoal 0x007A6CA0), its search the move update's
            // flag 3. Before the move update's own tests, as there.
            if let Some(follow) = performer.follow
                && world.0.get(object.0).and_then(|o| o.current.as_ref()).map(|c| c.id) == Some(follow.command)
            {
                let target = world.0.get(follow.target).map(|t| Vec3::from_array(t.position));
                let gone = target.is_none()
                    || move_update::target_gone(
                        world.0.is_dead(follow.target),
                        follow.allow_dead,
                        follow.target == object.0,
                        0.0,
                    );
                if gone {
                    performer.deadline = None;
                    performer.moving = false;
                    performer.goal = None;
                    performer.band = None;
                    performer.talking = None;
                    performer.follow = None;
                    walker.stop(true);
                    world.0.complete(object.0, paragon_script::TARGET_DESTROYED);
                    let pause = performer.pause;
                    transitions.play(&mut player, pause, BLEND).repeat();
                    trace_lines.push(format!("{now:.2} s: object {} loses its target", object.0));
                    continue;
                }
                if let Some(there) = target
                    && super::attack::goal_moved(Some(follow.seen), at.translation.truncate(), there.truncate(), false)
                {
                    performer.follow = Some(move_update::Follow {
                        seen: there.truncate(),
                        ..follow
                    });
                    performer.searching = Some(Searching {
                        command: follow.command,
                        goal: there,
                        range: follow.range,
                        calls: 0,
                        then: Then::Regoal,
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
                        grid.as_deref(),
                        object.0,
                        &mut body,
                        now,
                    );
                    continue;
                }
            }
            // A creature in the way (the move update 0x007A9130, read 2026-10-25, checked by lib-agent-2 in DAOLib 1e13674:
            // `paragon_script::in_way`). Waiting (state 4), the update answers 0x007A3190(creature, 0) at its head
            // (0x007A9190): nothing walks, no standing is counted, no arrival. Not ported: that answer's -8 when 0x007A2AE0
            // says the command is done, and 0x007A3B90 (0x007A961A), which in a conversation (mode 4) holds a walker about
            // to step into the dialogue's rectangle in state 4 with the timer 0x7FFFFFFF.
            if matches!(performer.blocked, paragon_script::in_way::Blocked::Waiting(_)) {
                continue;
            }
            // State 2: its way searched afresh to the same goal (0x007A9190 forces flag 3; 0x007A9240), the standing
            // count kept (0x007A9250 resets it only for another state).
            if performer.blocked == paragon_script::in_way::Blocked::Repath
                && let Some(goal) = performer.held.take().or_else(|| walker.path.last().copied())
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
                    grid.as_deref(),
                    object.0,
                    &mut body,
                    now,
                );
                continue;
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
                    .is_some_and(|c| c.flag(paragon_script::in_way::FLAG_FOLLOW));
                let in_combat = fighting(&world.0, object.0);
                let data = InstallData::new(&install.0, None);
                let mut f = paragon_script::Functions::new(&mut world.0);
                f.data = Some(&data);
                let verdict = paragon_script::in_way::step(
                    &mut f,
                    object.0,
                    at.translation.to_array(),
                    (next - at.translation).to_array(),
                    follow,
                    in_combat,
                    &mut performer.blocked,
                    &|w, o| fighting(w, o),
                    // The rooms' visibility (the candidates' room mask, as perception's; every room without a ground).
                    &|w, a, b| ground.as_deref().is_none_or(|g| g.views(w, a, b)),
                );
                match verdict {
                    paragon_script::in_way::Verdict::Done => {
                        walker.stop(true);
                        performer.band = None;
                        met_controlled = true;
                        trace_lines.push(format!("{now:.2} s: object {} met the controlled creature", object.0));
                    }
                    paragon_script::in_way::Verdict::Blocked => {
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
                    let goal = walker.path.last().copied().unwrap_or(at.translation);
                    walker.move_target = paragon_script::strafe::within_approach_range(
                        &f,
                        object.0,
                        goal.to_array(),
                        false,
                        walker.move_target.is_some(),
                    );
                }
            }
            // A walk with a band ends in the band and nowhere else (the move update 0x007A9130, after the controller's update
            // each frame: WithinBand(position, vector 1, float 2, 0) at 0x007A964C, then StopMovement(true) and the answer 1,
            // 0x007A9770): not on the path's end, not on the speed. Slot 33's arrival of a use (0x0074D0A0) answers 1 before
            // the update on the later runs of ApproachMelee, for a placeable that is no door (0x007AA893). A walk with no
            // band (a turn, a move through points) ends with its path, as before.
            let here = at.translation.truncate();
            let in_band = performer.band.is_some_and(|b| b.holds(here))
                || performer
                    .using
                    .is_some_and(|(target, spot)| move_update::use_arrived(&world, target, here, spot));
            if in_band {
                walker.stop(true);
            }
            if !in_band && !met_controlled {
                // Standing too long fails the move with -4 (#72): sub-action 14, a move to a location (0x007A99B0), ends in
                // the move update 0x007A9130, whose counter fails a walker that has stood under 2 cm for 1 s of updates under
                // 300 ms (2 s out of combat) (DAOLib dev/TURN_BASED.md, `Stall`); a use's walk is ApproachMelee's, the same
                // update. INFERRED: a move to an object's update (sub-action 52's 0x007A9BD0 also calls 0x007A9130; the
                // command's sub-action for a move to an object is not read) counts the same way.
                if (performer.band.is_some() || walker.next < walker.path.len())
                    && performer.stall.stood(
                        at.translation.truncate().to_array(),
                        time.delta_secs() * 1000.0,
                        fighting(&world.0, object.0),
                        paragon_script::ai_level(&world.0, object.0),
                    )
                {
                    performer.deadline = None;
                    performer.moving = false;
                    performer.goal = None;
                    // Slot 33's arrival is tested above, each update, so a use held short of its spot (the Fade's jump portals)
                    // has arrived before this.
                    performer.band = None;
                    performer.using = None;
                    performer.talking = None;
                    walker.stop(true);
                    world.0.complete(object.0, -4);
                    let pause = performer.pause;
                    transitions.play(&mut player, pause, BLEND).repeat();
                    trace_lines.push(format!("{now:.2} s: object {} stood too long", object.0));
                    continue;
                }
                if performer.band.is_some()
                    || walker.next < walker.path.len()
                    || walker.speed > 0.01
                    || walker.turning.is_some()
                {
                    continue;
                }
            }
            performer.deadline = None;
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
            if let Some((target, _)) = performer.using.take() {
                // Arrived: the band holds or slot 33 answered (above); the path's end outside both is the stall's -4.
                use_placeable(&mut world, &install.0, &mut cache, talks.as_deref(), target, object.0);
            }
            if let Some((target, file)) = performer.talking.take() {
                speak_to(&mut world.0, target, object.0, file);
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
                performer.moving = true;
                walker.running = false;
                walker.turning = Some(location);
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
            if walker.held.is_none() {
                let pause = performer.pause;
                transitions.play(&mut player, pause, MOVE_BLEND).repeat();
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
                world.0.complete(object.0, SUCCESSFUL);
                trace_lines.push(format!("{now:.2} s: object {} completes its command", object.0));
                if trace {
                    info!("{now:.2} s: object {} completes its command", object.0);
                }
                let pause = performer.pause;
                transitions.play(&mut player, pause, BLEND).repeat();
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
        let Some(mut command) = world.0.start_next(object.0).cloned() else {
            continue;
        };
        let mut resumed_animation = None;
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
                Resume::Waypoint(index) => {
                    if let Some(first) = command.ints.get_mut(1) {
                        *first = index;
                    }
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
        if command.kind == paragon_script::EXECUTE_EFFECT {
            continue;
        }
        // S5: an attack, begun here and carried out each frame by `Attacking::carry_out`.
        if command.kind == ATTACK {
            // Still sheathed when the swing starts, it draws (sub-action 50: lib-agent-2), at once. The draw
            // (sub-action 48, row 100 out of combat state) calls 0x006A7F30(1) through CCCreature::Play: its combat trees.
            if let Some(o) = world.0.get_mut(object.0) {
                if o.state.get("weapons_unsheathed").copied().unwrap_or(0) == 0
                    && o.state.get("combat_state").copied().unwrap_or(0) == 0
                {
                    performer.stance_wanted = true;
                }
                o.state.insert("weapons_unsheathed", 1);
            }
            let target = command
                .objects
                .first()
                .copied()
                .unwrap_or(paragon_script::OBJECT_INVALID);
            performer.attack = Some(AttackState {
                command: command.id,
                target,
                approach: Approach::new(now, approach_timeout(&command)),
                turning: false,
                swing: None,
            });
            let mut attack = Attacking {
                ground: ground.as_deref(),
                now,
                ms: time.delta_secs() * 1000.0,
                grid: grid.as_deref(),
                world: &mut world,
                install: &install.0,
                cache: &mut cache,
                talks: talks.as_deref(),
                trace: &mut trace_lines,
                log: trace,
                shots: &mut shots,
                arrows: &mut arrows,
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
        // A conversation, as CommandStartConversation's start does it (0x007452A0, commands.md): the
        // speaker walks within reach of the target, then EVENT_TYPE_DIALOGUE (18) is run on the
        // target's script, its creator the speaker and resource 0 the dialog named (rules_core's
        // UT_Talk begins it). Reach: a creature's (InteractRadius 0) is max(3, PerSpace + 1), taken
        // as 3; a placeable's is a spot before it, here the walkable ground nearest it.
        if command.kind == START_CONVERSATION {
            let target = command
                .objects
                .first()
                .copied()
                .unwrap_or(paragon_script::OBJECT_INVALID);
            let file = command.strings.first().cloned().unwrap_or_default();
            let Some(there) = world.0.get(target).map(|o| (Vec3::from_array(o.position), o.kind)) else {
                // The exe faults on a missing target (no check at 0x00745355).
                world.0.complete(object.0, FAILED);
                continue;
            };
            let here = at.translation;
            let placeable = there.1 == paragon_script::ObjectType::Placeable;
            if !placeable && here.truncate().distance(there.0.truncate()) <= TALK_REACH {
                speak_to(&mut world.0, target, object.0, file);
                continue;
            }
            // The walk is sub-action 15 to a creature, 14 to a placeable's spot (0x007452A0), each running the move
            // update 0x007A9130 from its first run (0x007AA200, 0x007A99B0): its search answers as a move's
            // ([`step_search`]), a door's 6 failing the command with -9 for the scripts to open the door.
            performer.follow = (!placeable).then_some(move_update::Follow {
                command: command.id,
                target,
                seen: there.0.truncate(),
                range: (TALK_REACH, 0.0),
                allow_dead: command.flag(13),
            });
            performer.searching = Some(Searching {
                command: command.id,
                goal: there.0,
                range: if placeable { (0.0, 0.0) } else { (TALK_REACH, 0.0) },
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
                grid.as_deref(),
                object.0,
                &mut body,
                now,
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
                            range: (paragon_script::interact::REPOSITION_RANGE, 0.0),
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
                            grid.as_deref(),
                            object.0,
                            &mut body,
                            now,
                        );
                    } else if playing {
                        interact::switch_off(&mut world, object.0);
                    }
                }
            }
            continue;
        }
        // A turn to a facing (the game's degrees, as GetFacing gives them): turned toward at the
        // mover's rate (sub-action 42, TurnToward: commands.md), done once faced.
        if command.kind == TURN {
            // CommandTurn's angle is a script facing (0x0066E9D0 builds (-sin a, -cos a)): the walker's is the engine's.
            let to = paragon_script::mirror_facing(command.floats.first().copied().unwrap_or(0.0)).to_radians();
            walker.turning = Some(to);
            performer.moving = true;
            // The standing turn, its clip over 30 degrees out of combat, is the movement controller's (state 4:
            // movement/walk.rs); the command is done once faced.
            walker.running = false;
            continue;
        }
        // Sheathing (sub-action 48, commands.md): see `sheathing`.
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
        // A weapon switch (sub-action 22, ForScript_SwitchWeaponSet): the set made active, the drawn
        // state kept. Not yet: the new set's models drawn on the creature.
        if command.kind == SWITCH_WEAPON_SETS {
            let set = command.ints.first().copied().unwrap_or(-1);
            with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                paragon_script::switch_weapon_set(f, object.0, set);
            });
            world.0.complete(object.0, SUCCESSFUL);
            continue;
        }
        // A flight (sub-action 47, commands.md): done once at the place and facing. Stand-in: put
        // there at once, the fly animations not read.
        if command.kind == FLY {
            if let Some(l) = command.location {
                at.translation = Vec3::from_array(l.position);
                walker.facing = l.facing.to_radians();
                at.rotation = Quat::from_rotation_z(walker.facing);
                walker.stop(true);
            }
            world.0.complete(object.0, SUCCESSFUL);
            continue;
        }
        // A move through several places, from the one asked (looping is not done): a path over the
        // grid through each.
        if command.kind == MOVE_TO_POINTS {
            let first = command.ints.get(1).copied().unwrap_or(0).max(0) as usize;
            let goals: Vec<Vec2> = command
                .locations
                .iter()
                .skip(first)
                .map(|l| Vec2::new(l.position[0], l.position[1]))
                .collect();
            // Sub-action 52 (0x007A9BD0) runs the move update 0x007A9130 to its current point (vector 5 + int 5) from its
            // first run: the first leg's search answers as a move's ([`step_search`]), its 6 the sub-action's -9 (the
            // update sets flag 4 and answers -9, and 0x007A9F4D returns it). The legs after it are searched at once when
            // the first is due, and one that has no path fails the move with -4 before it walks (inferred, Paragon's: the
            // engine searches each next leg ahead while the current one is walked, with the update's flags 9; a 6 there
            // does not fail the command, the next run searches the current point again, and the 6 ends it only when that
            // point's leg is searched afresh as the current one, DAOLib dev/PATHFINDING.md "Every walk's search, its
            // answers and a retarget", the order inferred).
            let Some((&first, rest)) = goals.split_first() else {
                world.0.complete(object.0, SUCCESSFUL);
                continue;
            };
            performer.searching = Some(Searching {
                command: command.id,
                goal: first.extend(0.0),
                range: (0.0, 0.0),
                calls: 0,
                then: Then::Points { rest: rest.to_vec() },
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
                grid.as_deref(),
                object.0,
                &mut body,
                now,
            );
            continue;
        }
        // A use of an object (CommandUseObject, a click on a placeable), as lib-agent-2 read the
        // engine (sub-actions 4 and 21): a walk to its melee-ring spot (doors::use_spot: the placeable's patch
        // for its state turned by its facing, a 0.5 m margin, the user's PersonalSpace and its InteractRadius
        // out), then EVENT_TYPE_USE queued to it, the user its creator, int 0 whether the user is on its front
        // side; no animation, and the command done once USE is queued. Arrival is any of: within 1.0 of the
        // placeable's centre, no farther from it than the spot is, or on the spot (0x0074D0A0). A path barred by a
        // door (answer 6) ends the command with -9 and the blocker (find_route), the scripts' to answer. Not
        // checked: line of sight, the state's actions.
        if command.kind == USE_OBJECT {
            let Some(target) = command.objects.first().copied() else {
                world.0.complete(object.0, FAILED);
                continue;
            };
            let Some(there) = world.0.get(target).map(|o| Vec3::from_array(o.position)) else {
                world.0.complete(object.0, FAILED);
                continue;
            };
            let here = at.translation;
            // The action asked for, kept on the placeable for GetPlaceableAction (the engine's
            // +0x68C), whatever the walk's end.
            let action = command.ints.first().copied().unwrap_or(0);
            if let Some(p) = world.0.get_mut(target) {
                p.state.insert("placeable_action", action);
            }
            let personal_space = with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                paragon_script::per_space(f, object.0)
            });
            let ask = |world: &ScriptWorld, retry: bool| {
                grid.as_ref().map_or(Some(there.truncate()), |g| {
                    let target = world.0.get(target)?;
                    let ground = crate::movement::ground::current();
                    crate::world::doors::use_spot(
                        &install.0,
                        &g.0,
                        target,
                        ground.as_ref(),
                        here,
                        personal_space,
                        retry,
                    )
                })
            };
            let Some(spot) = ask(&world, false) else {
                // COMMAND_FAILED_NO_SPACE_IN_MELEE_RING.
                world.0.complete(object.0, -5);
                continue;
            };
            let from_centre = here.truncate().distance(there.truncate());
            if from_centre <= 1.0
                || from_centre <= spot.distance(there.truncate())
                || here.truncate().distance(spot) < 0.05
            {
                use_placeable(&mut world, &install.0, &mut cache, talks.as_deref(), target, object.0);
                world.0.complete(object.0, SUCCESSFUL);
                continue;
            }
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
                grid.as_deref(),
                object.0,
                &mut body,
                now,
            );
            continue;
        }
        // A move to an object (0x00746F00, commands.md): to a placeable, its use spot (here the
        // walkable ground nearest it, as for a use); to anything else, within float 0's range of it
        // (ApproachRanged), or, where float 4 is set (MoveAwayFromObject), to the point
        // `flee_goal` finds (0x007A5450, read: a straight walk to a point float 4 from the target, else no path).
        if command.kind == MOVE_TO_OBJECT
            && let Some(target) = command.objects.first().and_then(|o| world.0.get(*o))
        {
            let there = Vec3::from_array(target.position).truncate();
            let placeable = target.kind == paragon_script::ObjectType::Placeable;
            let here = at.translation.truncate();
            // ApproachRanged (0x007AA200) clamps floats 0 and 1 first (ClampRangeFloats 0x007A2270), tests the band
            // (WithinBand 0x007A3090) and walks to a goal float 1 from the target (`move_update::plain_goal`).
            let (range, least) = move_update::clamp_range(
                command.floats.first().copied().unwrap_or(0.0),
                command.floats.get(1).copied().unwrap_or(0.0),
            );
            let away = command.floats.get(4).copied().unwrap_or(0.0);
            // ApproachTargetValid (0x007A59C0, the -7 exit of 0x007AA28B): a dead target, unless flag 13 allows it, or the
            // creature itself with no away distance, is a target gone. (Tested at the start only; the engine tests it on
            // every update of the approach.)
            if !placeable
                && (move_update::target_gone(
                    world.0.is_dead(target.id),
                    command.flag(13),
                    command.objects[0] == object.0,
                    away,
                ))
            {
                world.0.complete(object.0, paragon_script::TARGET_DESTROYED);
                continue;
            }
            // Away from a creature (0x007A5450): a point `away` from the target, straight to walk, none else.
            let flee = (!placeable && away != 0.0).then(|| {
                with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                    paragon_script::per_space(f, object.0)
                })
            });
            // The approach (sub-action 4 to a placeable, 15 to anything else: 0x00746F00) runs the move update 0x007A9130
            // from its first run (0x007AA7BA, 0x007AA200): a search, as a move's ([`step_search`]), unless the creature
            // is in range already or flees (0x007A5450's straight walk: the goal's RequestPath answers 1 at once).
            let deadline = command.floats.get(5).copied().filter(|t| *t > 0.0).map(|t| now + t);
            if placeable
                || (flee.is_none() && !paragon_script::within_band(here.to_array(), there.to_array(), range, least))
            {
                performer.follow = (!placeable && flee.is_none()).then_some(move_update::Follow {
                    command: command.id,
                    target: command.objects[0],
                    seen: there,
                    range: (range, least),
                    allow_dead: command.flag(13),
                });
                performer.searching = Some(Searching {
                    command: command.id,
                    goal: there.extend(0.0),
                    range: if placeable { (0.0, 0.0) } else { (range, least) },
                    calls: 0,
                    then: Then::Object { deadline },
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
                    grid.as_deref(),
                    object.0,
                    &mut body,
                    now,
                );
                continue;
            }
            let path = grid.as_ref().and_then(|g| {
                if let Some(space) = flee {
                    // The mover as the pathfinder sees it, its class too: a ghost (the wisps) minds no creature's stamp (kind 6).
                    let mover = mover_of(&install.0, &world.0, object.0);
                    // 0x007A5450 lifts the mover's own stamp (LiftObstacle 0x00A627D0 at 0x007A553C) before any candidate and puts it
                    // back on both exits (PlaceObstacle 0x006A3BC0 at 0x007A596D, 0x007A59A3); the target's is not lifted (DAOLib
                    // dev/PATHFINDING.md "The away goal"). Without it a class 0 mover's start cell is kind 6 and the straight
                    // walk (Direct 0x00A626F0) fails at its first sample.
                    let lifted = g.0.lifted(object.0);
                    let grid = lifted.as_ref().unwrap_or(&g.0);
                    let goal = paragon_script::flee_goal(
                        here.to_array(),
                        there.to_array(),
                        away,
                        space,
                        &mut |n| world.0.random_below(n),
                        &|p, strict| grid.is_free_with(Vec2::from_array(p), space * 0.5, false, strict),
                        &|p| grid.direct(here, Vec2::from_array(p), mover),
                    )?;
                    let goal = Vec2::from_array(goal);
                    Some(vec![at.translation, goal.extend(g.0.ground(goal))])
                } else {
                    Some(vec![at.translation])
                }
            });
            match path {
                Some(path) if path.len() >= 2 => {
                    walker.running = runs(run_flag(&command), fighting(&world.0, object.0), &path);
                    // Away from the target: the away goal is vector 1, float 2 = float 0 - float 1 (0x007A99E5's twin, 0x007AA2B5).
                    performer.band = path
                        .last()
                        .map(|g| move_update::Band::ranged(g.truncate(), range, least));
                    walker.path = path;
                    walker.next = 1;
                    performer.moving = true;
                    // The approach's timeout, only where the command carries one in its float 5 (DAOLib dev/TURN_BASED.md,
                    // "What ends an approach otherwise": from the approach's first run, -10 when it runs out).
                    performer.deadline = deadline;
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
            let Some(target) = target.map(Vec3::from_array) else {
                if trace {
                    info!(
                        "{now:.2} s: object {} has no target to move to ({:?})",
                        object.0, command.objects
                    );
                }
                // CommandMoveToObject's start (0x00746F00) with an id that names no object adds no sub-action, and a
                // command with none ends in success (DAOLib dev/script_commands/commands.md); the others fail.
                world.0.complete(
                    object.0,
                    if command.kind == MOVE_TO_OBJECT {
                        SUCCESSFUL
                    } else {
                        FAILED
                    },
                );
                continue;
            };
            // A jump (0x007A4100 to a location, 20 m; JumpToObject's, 5 m; lib-agent-2-jumpz.md): to
            // GetSafeLocation's point about the target, reachable, on the ground; with none the command
            // fails and the creature stays. Without a grid, the target as given. A jump to an object
            // aims at `jump_spot` (0x006AA440): a follower sent to the controlled creature takes its
            // slot of the arrival formation, another creature target a spot at both personal spaces.
            if matches!(command.kind, JUMP_TO_LOCATION | JUMP_TO_OBJECT) {
                let target = match (command.kind, command.objects.first()) {
                    (JUMP_TO_OBJECT, Some(&to)) => {
                        with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                            paragon_script::jump_spot(f, object.0, to)
                        })
                        .map_or(target, Vec3::from_array)
                    }
                    _ => target,
                };
                let reach = if command.kind == JUMP_TO_LOCATION { 20.0 } else { 5.0 };
                // Both executors call GetSafeLocation with creatureCheck 1 (0x007A4100 and JumpToObject's, DAOLib
                // dev/PATHFINDING.md section 8B): the spot is clear of the other creatures' discs, so a party sent to
                // one waypoint stands apart, not stacked. Read 2026-11-01 (paragon-agent-2, two readings): the segment
                // test 0x0073D780 returns blocked where CreatureContactTest 0x0073D570 answers false for a disc it
                // crosses, and with its modes 0 (the trailing arguments here) it always does: any disc blocks.
                let probe = with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                    f.safe_probe(object.0, true)
                });
                info!("jump of {} to {target:?} (kind {})", object.0, command.kind);
                let target = match grid.as_ref() {
                    Some(g) => {
                        // Reachable: a jump to a location asks its command's flag 0 (0x007A4166, kept 0x007A4178, pushed
                        // 0x007A4272..0x007A427D), which CommandJumpToLocation sets (0x00670010); a jump to an object asks 0
                        // (`push 0` at 0x007A3F20). DAOLib PATHFINDING.md a91beef.
                        let reachable = command.kind == JUMP_TO_LOCATION && command.flag(0);
                        match crate::movement::walk::safe_spot(&g.0, target.to_array(), reach, reachable, None, &probe)
                        {
                            Some(spot) => {
                                info!("jump of {} safe spot {spot:?}", object.0);
                                Vec3::from_array(spot)
                            }
                            None => {
                                info!("jump of {} to {target:?} found no safe spot (reachable {reachable})", object.0);
                                world.0.complete(object.0, FAILED);
                                continue;
                            }
                        }
                    }
                    None => target,
                };
                // The jump ends in SetPosition, whose snap (0x006B1790, placement.rs) moves the creature off a shape or
                // another creature's controller its capsule would overlap there.
                let target = with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                    f.snap_placement(object.0, target.to_array())
                });
                let target = Vec3::from_array(target);
                info!("jump of {} lands at {target:?} from {:?}", object.0, at.translation);
                at.translation = target;
                // SetPositionBase stores the place at once: the next creature's jump this frame (a party sent to one
                // waypoint) reads it among the creatures' discs.
                if let Some(o) = world.0.get_mut(object.0) {
                    o.position = target.to_array();
                }
                // The jump commands re-attach the creature's own areas of effect (0x006B3070, DAOLib
                // dev/script_commands/aoe.md): they are set where it landed, as walking never does.
                with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                    f.carry_attached(object.0);
                });
                walker.stop(true);
                world.0.complete(object.0, SUCCESSFUL);
                continue;
            }
            // #34: a group move's member sets off after its delay (paragon-script's MOVE_DELAY).
            let delay = command.ints.get(paragon_script::MOVE_DELAY).copied().unwrap_or(0);
            if command.kind == MOVE_TO_LOCATION && delay > 0 {
                performer.start_at = Some(now + delay as f32 / 1000.0);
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
                grid.as_deref(),
                object.0,
                &mut body,
                now,
            );
            continue;
        }
        // A PlayAnimation, stepped as the exe's sub-action runs it (step_animation); it may end
        // on its first step.
        if command.kind == PLAY_ANIMATION {
            // Resumed (flag 0 set): at the animation and the phase the record names, for what is left of its step; the exe's
            // handler makes no play call then (0x007A4390), the clip is shown again from its start so the creature is not
            // left standing (inferred).
            if let Some((animation, phase, saved)) = resumed_animation {
                // The step is where the record puts it: TimeIndex gone of Length, the clip at that time (a loop's modulo its
                // length), and the record's other fields as read (a save taken now keeps them).
                let length = saved.length_ms.max(0) as f32 / 1000.0;
                let elapsed = (saved.elapsed_ms.max(0) as f32 / 1000.0).min(length);
                performer.animation = Some(PlayingAnimation::resumed(&command, animation, phase));
                if let Some(&(node, clip)) = performer.clips.get(&animation) {
                    transitions
                        .play(&mut player, node, BLEND)
                        .repeat()
                        .seek_to(clip_time(elapsed, clip, phase == 1));
                }
                performer.until = Some(now + length - elapsed);
                performer.step = Some((now - elapsed, length));
                performer.kept = Some(saved);
                continue;
            }
            performer.kept = None;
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
        if command.kind == paragon_script::DEATHBLOW {
            continue;
        }
        match begin(&command, now) {
            Some((until, node)) => {
                if let Some(node) = node {
                    transitions.play(&mut player, node, BLEND).repeat();
                }
                performer.until = Some(until);
            }
            None => world.0.complete(object.0, FAILED),
        }
    }
    projectile_sounds.write_batch(shots);
    arrows_seen.write_batch(arrows);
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
    let parts: Vec<&str> = spec.split(',').collect();
    let (Some(tag), Some(x), Some(y)) = (
        parts.first(),
        parts.get(1).and_then(|v| v.trim().parse::<f32>().ok()),
        parts.get(2).and_then(|v| v.trim().parse::<f32>().ok()),
    ) else {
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
    world.0.add_command(
        object,
        CommandData {
            kind: MOVE_TO_LOCATION,
            ints: vec![0, 0],
            location: Some(paragon_script::Location {
                area,
                position: [x, y, 0.0],
                facing: 0.0,
                orientation: Some([0.0; 3]),
            }),
            ..CommandData::default()
        },
    );
    info!("PARAGON_MOVE: {tag} (object {object}) to {x}, {y}");
}

/// How near a creature the one who starts a conversation with it walks: max(3, PerSpace + 1), the
/// creatures' PerSpace being under 2 (commands.md, CommandStartConversation).
const TALK_REACH: f32 = 3.0;

/// EVENT_TYPE_DIALOGUE (18) run on a creature's or placeable's script, as a start-conversation
/// command's sub-action 12 runs it: its creator the speaker, resource 0 the dialog named; the
/// command done with success.
pub(super) fn speak_to(world: &mut paragon_script::World, target: u32, speaker: u32, file: String) {
    let mut e = paragon_script::EventData::new(18);
    e.target = target;
    e.creator = speaker;
    e.resources = vec![file];
    let at = world.now;
    world.queue(paragon_script::Queued {
        at,
        event: e,
        script: None,
    });
    world.complete(speaker, SUCCESSFUL);
}

/// EVENT_TYPE_USE (14) to a placeable, its user the creator, int 0 1 where the user is on its
/// front side (the scripts' bVariation: a door swings away from its user). Its front is taken as
/// its model's +y turned by its facing. A body bag whose creature is still there is filled first, on any
/// use (0x006B9620, before the action check of sub-action 21: `paragon_script::fill_body_bag`).
pub(super) fn use_placeable(
    script: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    target: u32,
    user: u32,
) {
    with_functions(script, install, cache, talks, |f| {
        paragon_script::fill_body_bag(f, target)
    });
    let world = &mut script.0;
    // A creature using a placeable with TrapFlag 1 springs its trap (event 16, where enabled) and the use returns without
    // USE (`CSSubActionHandler::UseObject` 0x007A78F0). INFERRED: after the body bag's fill, which is the creature's
    // (0x006B9620), before UseObject's own action check.
    if paragon_script::traps::trap_on_use(world, target, user) {
        info!("trap {}", world.get(target).map_or("?", |o| o.tag.as_str()));
        return;
    }
    let front = match (world.get(target), world.get(user)) {
        (Some(p), Some(u)) => {
            let facing = p.facing.to_radians();
            let ahead = Vec2::new(-facing.sin(), facing.cos());
            let to_user = Vec2::new(u.position[0] - p.position[0], u.position[1] - p.position[1]);
            ahead.dot(to_user) > 0.0
        }
        _ => true,
    };
    let mut e = paragon_script::EventData::new(14);
    e.target = target;
    e.creator = user;
    e.ints = vec![i32::from(front)];
    let at = world.now;
    world.queue(paragon_script::Queued {
        at,
        event: e,
        script: None,
    });
    info!("use {}", world.get(target).map_or("?", |o| o.tag.as_str()));
}

/// What a command put back by a load does at its first step. (A saved list that is empty ends the command with success
/// before the host sees it: `World::restore_commands`.)
#[derive(Debug, PartialEq)]
enum Resume {
    /// A wait with so many seconds left, or a swing or a conjure saved after its first step (flag 0 set): its set-up is
    /// skipped and only the time left counts down. No clip is restarted and the impact event is lost, as the exe's (DAOLib
    /// dev/SAVES.md :98); the creature stands in its pause for that time, the command then ending with success.
    Timed(f32),
    /// An animation set up (flag 0): the animation now playing (the record's int 0), its phase (int 3: 0 a one-shot, 1 a
    /// loop, 2 the play-next tail) and the record itself, whose TimeIndex and Length say where the step is (0x007A4390).
    Animation {
        animation: i32,
        phase: u8,
        saved: paragon_script::Subaction,
    },
    /// A move through points (52): the waypoint index it was at; the route is made again from where the creature stands.
    Waypoint(i32),
    /// The handler's first step as for a new command: the moves 4, 14 and 15 and the turn (the route made again from
    /// the present place, the full timeout, ended at once if in reach; the turn from the present facing), a swing or a
    /// conjure saved before its first step (flag 0 clear), a one-tick step still in the list (50, 8, 2, 48).
    Begin,
}

/// How a command with these saved sub-actions resumes. The waits' and animations' own time and phase are kept; the
/// others are the nearest behaviour, a fresh begin, which is said.
fn resume_of(command: &CommandData, subs: &[paragon_script::Subaction]) -> Resume {
    use paragon_script::{
        SUBACTION_ANIMATION, SUBACTION_CONJURE, SUBACTION_MOVE_POINTS, SUBACTION_SWING, SUBACTION_WAIT,
    };
    let find = |kind: u32| subs.iter().find(|s| s.kind == kind);
    match command.kind {
        WAIT => find(SUBACTION_WAIT).map_or(Resume::Begin, |s| {
            // The duration is Length, seeded from data int 0 only where Length is 0 (0x007A20C0); the runner counts
            // TimeIndex only for a timed sub-action, so an untimed one has all its duration left.
            let (total, elapsed) = if s.length_ms > 0 {
                (s.length_ms, s.elapsed_ms)
            } else {
                (s.ints.first().copied().unwrap_or(0), 0)
            };
            Resume::Timed((total - elapsed).max(0) as f32 / 1000.0)
        }),
        // Flag 0 is the set-up's: set, the handler only counts Length - TimeIndex down (a timed one, else nothing left).
        ATTACK | USE_ABILITY => subs
            .iter()
            .find(|s| {
                matches!(s.kind, SUBACTION_SWING | SUBACTION_CONJURE) && s.flags.first().copied().unwrap_or(false)
            })
            .map_or(Resume::Begin, |s| {
                let left = if s.length_ms > 0 { s.length_ms - s.elapsed_ms } else { 0 };
                Resume::Timed(left.max(0) as f32 / 1000.0)
            }),
        MOVE_TO_POINTS => find(SUBACTION_MOVE_POINTS)
            .and_then(|s| s.ints.get(5).copied())
            .map_or(Resume::Begin, |i| Resume::Waypoint(i.max(0))),
        // Flag 0 clear: the set-up has not run, the handler plays the clip from its top.
        PLAY_ANIMATION => find(SUBACTION_ANIMATION)
            .filter(|s| s.flags.first().copied().unwrap_or(false))
            .map_or(Resume::Begin, |s| Resume::Animation {
                animation: s.ints.first().copied().unwrap_or(0),
                phase: s.ints.get(3).copied().unwrap_or(0).clamp(0, 2) as u8,
                saved: s.clone(),
            }),
        _ => Resume::Begin,
    }
}

/// The sub-actions of the command under way that a save keeps (`SubAction::Write` 0x00743C70: type, flag, interruptible
/// byte, TimeIndex, LastTimeIndex, Length, StartTime, data; DAOLib dev/SAVES.md :158) for the two the host can say, read
/// back by `resume_of`: the wait (36), whose Length is the whole wait and TimeIndex what has gone (0x007A20C0), and the
/// animation (37) with its flag 0 set once its set-up is done, the animation now playing in int 0 and the phase in int 3
/// (0x007A4390), the command's other ints and flags (flag 4 the play-next) as its constructor made them. Any other
/// command is none: a save of it begins it again. Inferred: the animation's Length and TimeIndex are the step's own (the
/// exe accumulates them over its phases, so a left of Length - TimeIndex is the same), and the interruptible byte is 0.
pub(crate) fn live_subactions(
    command: &CommandData,
    until: Option<f32>,
    animating: Option<(&PlayingAnimation, (f32, f32))>,
    kept: Option<&paragon_script::Subaction>,
    now: f32,
) -> Option<Vec<paragon_script::Subaction>> {
    use paragon_script::{SUBACTION_ANIMATION, SUBACTION_WAIT, Subaction};
    let ms = |seconds: f32| (seconds * 1000.0).round() as i32;
    match command.kind {
        WAIT => {
            let total = ms(command.floats.first().copied().unwrap_or(0.0)).max(0);
            let left = ms((until? - now).max(0.0)).min(total);
            Some(vec![Subaction {
                kind: SUBACTION_WAIT,
                elapsed_ms: total - left,
                last_ms: total - left,
                length_ms: total,
                ints: vec![total],
                ..Subaction::default()
            }])
        }
        PLAY_ANIMATION => {
            let (playing, (began, seconds)) = animating?;
            let length = ms(seconds).max(0);
            let elapsed = ms((now - began).max(0.0)).min(length);
            let data = crate::save::savecommand::saved_from_command(command).data;
            let mut ints = data.ints;
            ints.resize(ints.len().max(4), 0);
            ints[0] = playing.animation;
            ints[3] = i32::from(playing.phase().unwrap_or(0));
            let mut flags: Vec<bool> = data.bools.iter().map(|b| *b != 0).collect();
            flags.resize(flags.len().max(1), false);
            flags[0] = true;
            Some(vec![Subaction {
                kind: SUBACTION_ANIMATION,
                elapsed_ms: elapsed,
                length_ms: length,
                ints,
                flags,
                // What a load put back stands as read, the sub-action's own bytes (CoreSubaction, the interruptible byte,
                // LastTimeIndex, the delay): nothing in the exe's runner (0x0073CB60) moves them.
                // A new one has CoreSubaction set (inferred: every animation sub-action of the late-game save has it).
                flag: kept.is_none_or(|k| k.flag),
                interruptable: kept.map_or(0, |k| k.interruptable),
                last_ms: kept.map_or(0, |k| k.last_ms),
                delay_ms: kept.map_or(0, |k| k.delay_ms),
                // The data's other arrays (the four floats of an animation) as read.
                floats: kept.map(|k| k.floats.clone()).unwrap_or_default(),
                objects: kept.map(|k| k.objects.clone()).unwrap_or_default(),
                strings: kept.map(|k| k.strings.clone()).unwrap_or_default(),
                vectors: kept.map(|k| k.vectors.clone()).unwrap_or_default(),
                quaternions: kept.map(|k| k.quaternions.clone()).unwrap_or_default(),
            }])
        }
        _ => None,
    }
}

/// The sub-action 51 of a creature's ExecuteEffect under way. The handler keeps its record while the same effect shows (it
/// writes the record only for an effect of another type than int 0: 0x007AAC10), so a record a load put back and the
/// performer has not taken up stands; else it is made of the effect shown (`execute_effect_subaction`).
fn executing_effect_subactions(
    world: &paragon_script::World,
    object: u32,
    data: &dyn paragon_script::Data,
) -> Option<Vec<paragon_script::Subaction>> {
    // An inactive creature's update and steps do not run (0x006BE6FF; INFERRED, #169): its 32 stands queued, as the
    // game's file has it, and is not begun here.
    if !world.get(object)?.active {
        return None;
    }
    let shown = execute_effect_subaction(world, object, data)?;
    let kept = world.get(object)?.resumed.as_ref().filter(|subs| {
        subs.iter()
            .any(|s| s.kind == shown.kind && s.ints.first() == shown.ints.first())
    });
    Some(kept.cloned().unwrap_or_else(|| vec![shown]))
}

/// The running game's commands' sub-actions for a save, derived from the performers when it is taken (no per-frame copy:
/// `live_subactions`): what `capture` asks of an object and its command under way.
pub(crate) fn live_of(
    world: &bevy::ecs::world::World,
) -> impl Fn(u32, &CommandData) -> Option<Vec<paragon_script::Subaction>> + '_ {
    let script = world.get_resource::<ScriptWorld>();
    let install = world.get_resource::<crate::world::level::Install>();
    let now = script.map_or(0.0, creature_clock);
    let mut held = std::collections::HashMap::new();
    for entity in world.iter_entities() {
        if let (Some(object), Some(performer)) = (entity.get::<ScriptObject>(), entity.get::<Performer>()) {
            let animating = performer.animation.clone().zip(performer.step);
            held.insert(object.0, (performer.until, animating, performer.kept.clone()));
        }
    }
    move |object, command| {
        if command.kind == paragon_script::EXECUTE_EFFECT {
            return executing_effect_subactions(&script?.0, object, &InstallData::new(&install?.0, None));
        }
        let (until, animating, kept) = held.get(&object)?;
        live_subactions(
            command,
            *until,
            animating.as_ref().map(|(p, s)| (p, *s)),
            kept.as_ref(),
            now,
        )
    }
}

/// Where a clip of `clip` seconds is when its step has run `elapsed` seconds: a loop's step runs over its repeats, so the time is
/// the remainder; any other holds its end.
fn clip_time(elapsed: f32, clip: f32, looping: bool) -> f32 {
    if clip <= 0.0 {
        0.0
    } else if looping {
        elapsed % clip
    } else {
        elapsed.min(clip)
    }
}

/// When a Wait ends, or None for a command not carried out here.
fn begin(command: &CommandData, now: f32) -> Option<(f32, Option<AnimationNodeIndex>)> {
    match command.kind {
        WAIT => Some((now + command.floats.first().copied().unwrap_or(0.0), None)),
        _ => None,
    }
}

#[cfg(test)]
mod resume_tests {
    use super::*;
    use paragon_script::{
        SUBACTION_ANIMATION, SUBACTION_CONJURE, SUBACTION_MOVE_POINTS, SUBACTION_PENDING, SUBACTION_SWING,
        SUBACTION_WAIT, Subaction,
    };

    fn sub(kind: u32, elapsed_ms: i32, length_ms: i32) -> Subaction {
        Subaction {
            kind,
            elapsed_ms,
            length_ms,
            ..Subaction::default()
        }
    }

    fn flagged(s: Subaction) -> Subaction {
        Subaction { flags: vec![true], ..s }
    }

    fn of(kind: i32) -> CommandData {
        CommandData {
            kind,
            ..CommandData::default()
        }
    }

    /// What a save keeps of a wait and an animation under way is what `resume_of` reads back (SubAction::Write 0x00743C70).
    #[test]
    fn a_wait_and_an_animation_under_way_are_kept_for_a_save() {
        let wait = CommandData {
            kind: WAIT,
            floats: vec![2.0],
            ..CommandData::default()
        };
        // 2 s from t = 10 s, now 10.5: 500 ms gone.
        let subs = live_subactions(&wait, Some(12.0), None, None, 10.5).expect("a wait is kept");
        assert_eq!(
            (subs[0].kind, subs[0].length_ms, subs[0].elapsed_ms),
            (SUBACTION_WAIT, 2000, 500)
        );
        assert_eq!(resume_of(&wait, &subs), Resume::Timed(1.5));
        // A wait with no end set (not yet begun) is none: it begins again.
        assert_eq!(live_subactions(&wait, None, None, None, 1.0), None);
        let play = CommandData {
            kind: PLAY_ANIMATION,
            ints: vec![5, 1, 0, 1],
            ..CommandData::default()
        };
        // The tail (phase 2) of animation 9, its step began at 11 s and lasts 2 s, now 12.25 s: the record keeps the
        // animation now playing (int 0) and the phase (int 3), flag 0 set and the play-next flag (4) as it was.
        let playing = PlayingAnimation::resumed(&play, 9, 2);
        let subs = live_subactions(&play, Some(13.0), Some((&playing, (11.0, 2.0))), None, 12.25)
            .expect("an animation is kept");
        assert_eq!(
            (subs[0].kind, subs[0].length_ms, subs[0].elapsed_ms),
            (SUBACTION_ANIMATION, 2000, 1250)
        );
        assert_eq!((subs[0].ints[0], subs[0].ints[3]), (9, 2));
        assert!(subs[0].flags[0]);
        assert_eq!(
            resume_of(&play, &subs),
            Resume::Animation {
                animation: 9,
                phase: 2,
                saved: subs[0].clone()
            }
        );
        assert_eq!(live_subactions(&of(ATTACK), None, None, None, 0.0), None);
    }

    /// A resumed animation is saved again as it was read but for the time that has passed: its Length stays, its TimeIndex
    /// goes on from the record's, and the other fields stand (the file kept CoreSubaction 1 and LastTimeIndex 0).
    #[test]
    fn a_resumed_animation_is_kept_whole_for_the_next_save() {
        let play = CommandData {
            kind: PLAY_ANIMATION,
            ints: vec![5, 1, 0, 1],
            ..CommandData::default()
        };
        let saved = Subaction {
            flag: true,
            interruptable: 1,
            last_ms: 0,
            delay_ms: 0,
            ints: vec![9, 0, 0, 1],
            floats: vec![1.0, 0.0, 0.0, 0.5],
            ..flagged(sub(SUBACTION_ANIMATION, 10_888, 13_299))
        };
        let playing = PlayingAnimation::resumed(&play, 9, 1);
        // Resumed at t = 100 s: the step began 10.888 s before, and 2 s later 12 888 ms of 13 299 have gone.
        let kept = live_subactions(
            &play,
            None,
            Some((&playing, (100.0 - 10.888, 13.299))),
            Some(&saved),
            102.0,
        )
        .expect("an animation is kept");
        let back = &kept[0];
        assert_eq!((back.length_ms, back.elapsed_ms), (13_299, 12_888));
        assert_eq!((back.flag, back.interruptable, back.last_ms), (true, 1, 0));
        assert_eq!(back.floats, saved.floats);
    }

    #[test]
    fn a_clip_is_shown_at_the_steps_time() {
        assert_eq!(clip_time(5.5, 2.0, true), 1.5);
        assert_eq!(clip_time(5.5, 2.0, false), 2.0);
        assert_eq!(clip_time(1.0, 0.0, true), 0.0);
    }

    /// A command put back by a load resumes from its saved sub-actions (DAOLib dev/SAVES.md :92): an empty list ends it
    /// with success (the queue's), a wait and an animation keep their time left, the rest begins again.
    #[test]
    fn a_resumed_command_goes_on_from_its_sub_actions() {
        assert_eq!(
            resume_of(&of(WAIT), &[sub(SUBACTION_WAIT, 400, 1000)]),
            Resume::Timed(0.6)
        );
        assert_eq!(
            resume_of(&of(WAIT), &[sub(SUBACTION_WAIT, 2000, 1000)]),
            Resume::Timed(0.0)
        );
        let untimed = Subaction {
            ints: vec![1500],
            ..sub(SUBACTION_WAIT, 500, 0)
        };
        assert_eq!(
            resume_of(&of(WAIT), &[untimed]),
            Resume::Timed(1.5),
            "the duration from the data where none is kept, none of it spent (the runner counts only a timed one)"
        );
        let saved = Subaction {
            ints: vec![7, 0, 0, 1],
            ..flagged(sub(SUBACTION_ANIMATION, 1250, 3000))
        };
        assert_eq!(
            resume_of(&of(PLAY_ANIMATION), std::slice::from_ref(&saved)),
            Resume::Animation {
                animation: 7,
                phase: 1,
                saved
            }
        );
        assert_eq!(
            resume_of(&of(PLAY_ANIMATION), &[sub(SUBACTION_ANIMATION, 1250, 3000)]),
            Resume::Begin,
            "flag 0 clear: set up from the top"
        );
        assert_eq!(
            resume_of(&of(PLAY_ANIMATION), &[sub(SUBACTION_WAIT, 0, 0)]),
            Resume::Begin
        );
        assert_eq!(resume_of(&of(ATTACK), &[sub(SUBACTION_PENDING, 0, 0)]), Resume::Begin);
    }

    /// A swing or a conjure saved after its first step only counts its time down, with no impact; before it, it runs
    /// normally (DAOLib dev/SAVES.md :98).
    #[test]
    fn a_swing_or_conjure_waits_out_its_time_with_no_impact() {
        assert_eq!(
            resume_of(&of(ATTACK), &[flagged(sub(SUBACTION_SWING, 300, 1000))]),
            Resume::Timed(0.7)
        );
        assert_eq!(
            resume_of(&of(USE_ABILITY), &[flagged(sub(SUBACTION_CONJURE, 2500, 2000))]),
            Resume::Timed(0.0)
        );
        assert_eq!(
            resume_of(&of(ATTACK), &[sub(SUBACTION_SWING, 0, 0)]),
            Resume::Begin,
            "saved before its first step: PENDING and the clip, as new"
        );
        // A one-tick step in front of it is not a swing; the swing behind it decides.
        assert_eq!(
            resume_of(
                &of(ATTACK),
                &[sub(SUBACTION_PENDING, 0, 0), flagged(sub(SUBACTION_SWING, 100, 400))]
            ),
            Resume::Timed(0.3)
        );
        for one_tick in [50, 8, 2, 48] {
            assert_eq!(resume_of(&of(USE_ABILITY), &[sub(one_tick, 0, 0)]), Resume::Begin);
        }
    }

    /// The moves set up again (their flag 0 is blanked in the save), the turn keeps its flag and turns on from the
    /// present facing; the move through points keeps its waypoint index.
    #[test]
    fn moves_and_turns_begin_again_and_points_keep_their_index() {
        for (command, sub_kind) in [
            (MOVE_TO_LOCATION, 14),
            (MOVE_TO_OBJECT, 4),
            (MOVE_TO_OBJECT, 15),
            (TURN, 42),
        ] {
            assert_eq!(resume_of(&of(command), &[sub(sub_kind, 700, 0)]), Resume::Begin);
        }
        let points = Subaction {
            ints: vec![0, 0, 0, 0, 0, 2],
            ..sub(SUBACTION_MOVE_POINTS, 0, 0)
        };
        assert_eq!(resume_of(&of(MOVE_TO_POINTS), &[points]), Resume::Waypoint(2));
    }
}
