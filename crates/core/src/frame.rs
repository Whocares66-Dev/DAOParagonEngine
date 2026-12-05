//! The game's frame (`CClientExoApp::FrameUpdate` 0x005D7560 into `GameModeController::Update` 0x00641F90), its order
//! declared once ([`FRAME`]) and walked by [`FrameRun`], and the creatures' updates inside it, each creature's whole
//! before the next's (`World_Update` 0x0064B010, issue #435).
//!
//! # The frame's order
//!
//! A frame, in the exe's order, each step with the requirement that states it:
//!
//! 1. The clock. The world clock is advanced to the host's reading (`EC::WorldTimer::Advance` 0x00A35A10, in FrameUpdate
//!    before the controller's update; [`World::advance_clock`]). [game_modes `the_frames_clock_advances_before_the_switch`;
//!    frame `the_host_parts_run_under_the_mode_the_switch_entered_and_the_frames_clock`]
//! 2. The switch. The controller makes its one switch (`SwitchMode` 0x00641D30, CALL at 0x00641F9A): the modes' Leave
//!    and Enter with the host's mode parts ([`World::update_game_mode`]). [game_modes
//!    `a_frame_switches_then_runs_the_passes_then_the_modes_update`; world `the_switch_comes_before_the_worlds_gate_is_asked`]
//!    What the Leave and the Enter asked of the host's bodies (the dialogue's entry acts, a release's clip, the party
//!    after a conversation, 0x006911B2) is the host's part [`HostPart::Switched`], right after it. [frame
//!    `a_conversation_left_by_the_switch_is_left_at_the_switchs_host_part`]
//! 3. The gate. Steps 4 to 10 belong to a mode that runs the world (its slot +0x48 at 0x00641FA8, and the app's
//!    ClientAIMaster at 0x00641FBC; with no mode, `JZ` 0x00641FA4, none of them). A step marked [`Gate::Mode`] is passed
//!    over in any other mode; one marked [`Gate::Own`] runs in every frame and asks its own gate, which holds what the
//!    exe's gate holds and lets through what other callers of the same code run (the drain's [`crate::scripting::events::frame_drains`]).
//!    Each step's own gate also holds it while the clocks are stopped (0x0064A30B, 0x0064B027). [world
//!    `the_frames_gates_hold_the_objects_updates`, `the_frames_gates_hold_the_client_masters_walk`; game_modes
//!    `the_frame_updates_objects_only_in_a_mode_that_runs_the_world`]
//! 4. The client pass (`ClientAIMaster::Update` 0x0064A2D0, CALL at 0x00641FC0): its timer (0x0064A2D9), then each shown
//!    object's client update in the list's order (`UpdateFade` at 0x0064A44C, slot +0x160 at 0x0064A463; a creature's is
//!    `CCCreature::AIUpdate` 0x006BD4D0):
//!    - (a) the host's part, [`HostPart::Client`]: the clip events handed out (`DispatchAnimationEvents` 0x0069A600), the
//!      movement (slot 0x110, `UpdateMovement` 0x006BB890, with the root motion and the blocked tick), the body tilt
//!      (0x006A7AE0), the look-at, the fade [world `a_shown_object_gets_its_client_update_every_frame_outside_the_levels`];
//!    - (b) core's parts ([`client_parts`], #536): the shown corpses' decay (0x006BD58C), the cooldowns (`TickCooldowns`
//!      0x0071CA70), the quickbar (0x006BD6B0, 0x006BD6BE) [scripting `the_frames_drain_comes_after_the_client_pass`];
//!    - (c) last, the projectiles (`CProjectileManager::Update` 0x00679D20, 0x0064A4D2 to 0x0064A4F2), the host's part
//!      [`HostPart::Projectiles`], over its level's rays [world `the_projectiles_fly_by_the_frames_step_above_0`; frame
//!      `the_client_pass_and_the_projectiles_run_before_the_drain`].
//! 5. World_Update (`AIMaster::UpdateObjects` 0x0064B010, CALL at 0x00641FD1), which returns at once while the world is
//!    held (app +0x100, `JNZ` at 0x0064B027). [frame `world_update_0x0064b010_does_nothing_while_the_world_is_held`]
//! 6. The drain (`AIMaster::Update` 0x0064AF00 at 0x0064B047, [`crate::scripting::events::dispatch_budgeted`]), with no
//!    budget in mode 9; character creation's own drain (`GameModeCharGen::Update` 0x007193C0) and the area load steps'
//!    are let through here by its gate. [scripting `queue.rs`: the drain after the client pass, a no-delay event in the
//!    same drain, the budget; world `queue.rs`]
//! 7. Perception's creature trees rebuilt (`CCArea::RebuildCreatureTree` 0x00686C10 at 0x0064B05F) and the time slice's
//!    pass opened ([`begin`]). [world `creature_tree.rs`]
//! 8. The updates called out of the pass's order since the last frame ([`update_out_of_turn`], `SendAmbientContinue`
//!    0x007F26F0 at 0x007F27B3), each whole: the exe runs them inside that call, Paragon at the head of the pass.
//!    [frame `update_0x006be4b0_called_out_of_turn_runs_whole_with_the_held_time_before_the_pass_takes_the_creature`]
//! 9. The levels, 4 down to 0 (0x0064B064), each object taken by `LevelList::NextObject` (0x0064AC10 at 0x0064B0FB)
//!    under its level's budget (the table ending at 0x00B06B0C), active (+0x2C5), its slot +0x15C at 0x0064B160: a
//!    creature's `CCCreature::Update` 0x006BE4B0 ([`UpdateRun`], with the host's [`HostPart::Twitch`],
//!    [`HostPart::Statue`] and [`HostPart::Step`]), any other's [`object_update`]. [world `object_pass.rs`; scripting
//!    `an_event_the_objects_update_queues_waits_for_the_next_frames_drain`]
//! 10. The area list's step (`CCModule::UpdateAreaList`, `JMP 0x005FE200` at 0x0064B203; `UpdateStep` 0x006FA700 at
//!     0x005FE20D, [`update_step`]). [frame `world_update_0x0064b010_steps_the_area_list_after_the_levels`]
//! 11. The mode's update (slot +0x20, CALL at 0x00641FEA, in every mode with a mode object), core's part
//!     ([`mode_update`]): the explore mode's colour fade (0x0071318F) and `GameMode::Update`'s module (0x00694640). The
//!     host's part of it (the camera, the steering, the dialogue's update, the loading mode's routine) and the roof fade
//!     (0x005CC4D0 at 0x00641FFA) follow the frame, the host's own. [game_modes
//!     `an_order_the_modes_update_gives_is_met_by_the_next_frames_object_pass`, `the_module_is_updated_only_where_the_mode_allows`;
//!     frame `the_modes_update_runs_after_the_objects_updates`]
//!
//! The order is data ([`FRAME`]): each step is core's function over the game or the name of a part only the host can run
//! ([`HostPart`]), marked with its gate. [`FrameRun::begin`] makes the head (the clock, the switch, the gate) and
//! [`FrameRun::next`] runs core's steps over the game up to the next host part, which it answers: the host runs that part
//! with its own data and calls `next` again, holding nothing of the game between. The creatures' updates (step 9) are
//! walked the same way: core's parts of each up to each host part.
//!
//! Gaps: step 2's host part is stated by no core requirement (the dialogue's entry acts and a release's clip are the
//! app's, `conversation/dialogue/starting.rs` and `conversation/cutscene/frame_update.rs`); the app's client part (step
//! 4a) runs in every mode with its own gates (the throttle, a cut's hold) where the exe runs it only in a mode that runs
//! the world, so it is marked [`Gate::Own`]; the steps of `ClientAIMaster::Update` that Paragon does not hold (its own
//! queue of client events, 0x0064A328 to 0x0064A40B; `FlushDeferredRemovals` 0x00649C80; `VfxManager::Update` 0x0079E820;
//! the animation events' clear, slot 0x40 at 0x0064A4A6) are no step: the client events are not ported, the removals are
//! made where they are asked, the effects are the host's drawing and the clip events not taken are dropped by the
//! hand-out itself ([`crate::animation::clip_events::hand_out_clip_events`]).
//!
//! # The creatures' updates
//!
//! `World_Update` drains the AI events (`AIMaster::Update` 0x0064AF00, the host's [`crate::scripting::events::dispatch_budgeted`]), rebuilds
//! perception's creature trees (`CCArea::RebuildCreatureTree` 0x00686C10), then walks the AI levels 4 to 0 and, for each
//! creature its time slice reaches ([`crate::ai::ai_slice::next_creature`], the budget measured between creatures), runs that
//! creature's `CCCreature::Update` (0x006BE4B0) through to its commands' step before it takes the next. So what one
//! creature's update does (a COMMAND_COMPLETE run at once, a target killed, a ring refreshed, a creature moved by a step) is
//! seen by the updates after it in the same frame, as vanilla's are; what it queues (`AIMaster::AddEventDeltaTime`
//! 0x0064ACE0: one list, due-time order, FIFO among equals) waits for the next frame's drain, as the drain is behind it.
//!
//! The update, in the exe's order (audit order-creature-frame.md, V8a to V8h):
//! - V8a its `ObjectTimer` read: [`crate::ai::ai_slice::next_creature`];
//! - V8b the ambient flag, the ambient clock and its AMBIENT_CONTINUE run at once ([`ambient_part`]), then the host's
//!   twitch where the flag is set;
//! - V8c the effects' ageing and the death ([`crate::game::effects::age::age_effects`]), the pending effect ([`crate::game::effects::animation::pending_effect`]);
//! - V8d a hidden corpse's decay ([`crate::game::combat::decay::decay_corpse_hidden`]);
//! - V8e perception, in the modes that perceive ([`crate::game::combat::perception::perceive_one`]);
//! - V8f the statue block: the party byte, the threat table, the roam check, `ClearTargetIfGone`, regeneration, the melee
//!   rings ([`statue_block`]); then the host's part of it, the party's update for the controlled creature, and the twitch
//!   where the ambient flag is clear;
//! - V8g the heartbeat, and V8h the head of the commands' step ([`after_statue_block`]), then the host's command step.
//!
//! One creature's update is an [`UpdateRun`]: its `next` runs the core's parts in this order up to each part only the host
//! can run ([`HostPart`]: the twitch, the statue block's host part, the commands' step), which need the host's own data
//! (walkers, clips, the animation player); [`CreatureHost`] gives what the core's parts ask of the host. The app's world
//! pass and [`update_creatures`] (a host with no parts of its own) drive the same run, so the order is written once. The approach countdown (`TickApproachTimer` 0x006A2D10, between the
//! threat table and the roam check, its one caller 0x006BE7F5) is ticked in the host's part of the statue block
//! (scripting/abilities.rs `tick_approach`), where the countdown's state is kept.
//!
//! The idle twitch has its two places (0x006BE6D2 in the ambient branch, 0x006BE884 at the statue block's end), chosen by
//! the update's ambient flag ([`Turn`]): the host runs it after [`ambient_part`] where the flag is set, after its part of the
//! statue block where it is clear.
//!
//! The level lists hold the placeables, triggers and areas of effect too, at level 0 ([`crate::ai::ai_slice`]); their turns run
//! their own updates ([`object_update`]).

use crate::game::combat::perception::PerceptionFrame;
use crate::scripting::commands::Functions;
use crate::scripting::events::Dispatched;
use crate::world::World;

/// What the creatures' updates ask of the host: its level's rooms and sight. It only answers
/// questions and acts on nothing: what the host does is its [`HostPart`]s, which the walk hands back rather than calls.
/// Each answer is of the game as it stands at the question: a door a script of the frame's drain or an earlier object's
/// update opened is open to every later sight test of the frame (the room walk 0x00687EC0 reads the door's state at its
/// test, `CCPlaceable::DoorBlocks` 0x0074BCC0; the requirement is perception's
/// `a_door_blocks_sight_while_closed_and_active`, whose `immediately` this is).
pub trait CreatureHost {
    /// Whether the second creature stands in a room the first's room sees (perception's room part, 0x00685B50).
    fn views(&self, _world: &World, _a: u32, _b: u32) -> bool {
        true
    }
    /// The rooms a creature's room sees ([`crate::world::area::creature_tree::RoomsSeen`]), which the creature trees' branches
    /// keep at the rebuild (`KDCreatureBranch::GetNodeMasks` 0x0067E420) and a perceiver's query is made with (0x006B8674).
    fn rooms_seen(&self, _world: &World, _id: u32) -> crate::world::rooms::RoomMask {
        crate::world::rooms::RoomMask::ALL
    }
    /// Whether the first creature sees the second: the room walk (0x00687EC0) and the eye-to-eye ray (0x0067C530).
    fn sees(&self, _world: &World, _a: u32, _b: u32) -> bool {
        true
    }
}

/// A host with no level and no bodies: every room in view, every sight clear, no walls (a test, a tool).
pub struct OpenHost;

impl CreatureHost for OpenHost {}

/// What the frame's head leaves the creatures' updates.
#[derive(Debug)]
pub struct Frame {
    /// The frame's milliseconds on the world clock: what a creature is given where no pass is made.
    pub frame_ms: f32,
    perception: Option<PerceptionFrame>,
}

/// How a step of the frame is gated (the head's step 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    /// Run in every frame: the switch's host part and the mode's update (each mode asks its own, 0x00641FD6).
    Always,
    /// Passed over where the mode does not run the world (its slot +0x48 at 0x00641FA8).
    Mode,
    /// Run in every frame, the step asking its own gate, which holds it wherever the exe's does and lets through the
    /// other callers of the same code.
    Own,
}

/// A step of the frame: core's function over the game, or a part only the host runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// [`HostPart::Switched`].
    Switched,
    /// [`HostPart::Client`].
    Client,
    /// Core's parts of the client pass ([`client_parts`]).
    ClientParts,
    /// [`HostPart::Projectiles`].
    Projectiles,
    /// The AI events' drain ([`drain`]).
    Drain,
    /// World_Update past its drain: the creature trees, the pass and every object's update in it ([`begin`], [`Pass`]).
    Objects,
    /// The area list's step ([`update_step`]), where the objects' update ran.
    AreaStep,
    /// Core's part of the mode's update ([`mode_update`]).
    ModeUpdate,
}

/// A step as the frame declares it: what it is and how it is gated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declared {
    pub step: Step,
    pub gate: Gate,
}

/// The frame's steps after its head (the clock and the switch, [`FrameRun::begin`]), in the exe's order: the module's
/// head says each one's address and requirement.
pub const FRAME: [Declared; 8] = [
    Declared {
        step: Step::Switched,
        gate: Gate::Always,
    },
    Declared {
        step: Step::Client,
        gate: Gate::Own,
    },
    Declared {
        step: Step::ClientParts,
        gate: Gate::Mode,
    },
    // The projectiles' own gate (`World::projectile_update_secs`); the host's part also takes the uses that failed in
    // the frame before (0x007421C1), which no gate holds.
    Declared {
        step: Step::Projectiles,
        gate: Gate::Own,
    },
    Declared {
        step: Step::Drain,
        gate: Gate::Own,
    },
    Declared {
        step: Step::Objects,
        gate: Gate::Mode,
    },
    Declared {
        step: Step::AreaStep,
        gate: Gate::Mode,
    },
    Declared {
        step: Step::ModeUpdate,
        gate: Gate::Always,
    },
];

/// Core's parts of the client pass (`ClientAIMaster::Update` 0x0064A2D0, called at 0x00641FC0), for every object whose
/// client update runs this frame ([`World::client_secs`]): the cooldowns' tick (`TickCooldowns` 0x0071CA70), the shown
/// corpses' decay (0x006BD58C), the quickbar's step and rebuild (0x006BD6B0, 0x006BD6BE). The drain after it so reads them
/// as this frame's pass left them.
pub fn client_parts(f: &mut Functions<'_>, seconds: f32) {
    crate::world::properties::tick_cooldowns(f.game.world, seconds); // TickCooldowns 0x0071CA70
    crate::game::combat::decay::decay_corpses_shown(&mut f.game, seconds); // 0x006BD58C
    crate::gui::quickbar::update_quickbars_in_client_update(f, seconds); // 0x006BD6B0, 0x006BD6BE
}

/// The AI events' drain (`AIMaster::Update` 0x0064AF00, the first call of `World_Update` at 0x0064B047;
/// [`crate::scripting::events::dispatch_budgeted`], which asks its own gate) over the call's scripts and tables, what it
/// ran added to `done`.
pub fn drain(f: &mut Functions<'_>, done: &mut Dispatched) {
    let tables = f.game.tables;
    let world = &mut *f.game.world;
    let drained = match f.game.scripts.as_deref_mut() {
        Some(scripts) => crate::scripting::events::dispatch_budgeted(world, scripts, tables),
        None => crate::scripting::events::dispatch_budgeted(world, &mut crate::scripting::delivery::NoScripts, tables),
    };
    done.absorb(drained);
}

/// Core's part of the mode's update (the mode's slot +0x20, CALL at 0x00641FEA): the explore mode lets a colour fade go
/// (`GameModeExplore::Update` 0x00712F90, 0x0071318F; combat's update is the explore mode's), and `GameMode::Update`
/// (0x00694640) updates the module where the mode allows (0x006946B9, [`Functions::update_module`]).
pub fn mode_update(f: &mut Functions<'_>, seconds: f32) {
    if f.game.world.game_mode_controller.mode().is_explore_or_combat() {
        f.game.world.frame_effects.explore_colour_fade(seconds);
    }
    f.update_module(seconds);
}

/// One frame as it is walked: where it stands in [`FRAME`], whether its mode runs the world, its seconds, and the objects'
/// pass while it is under way. It holds no borrow of the game: the host lends the game to each [`FrameRun::next`].
#[derive(Debug)]
pub struct FrameRun {
    at: usize,
    runs_world: bool,
    seconds: f32,
    pass: Option<Pass>,
    /// Whether the objects' update ran: World_Update did not return at its head (0x0064B027).
    updated: bool,
    /// The switch the frame's head made, if any ([`World::update_game_mode`]).
    switched: Option<crate::game_modes::game_mode_controller::Switch>,
}

impl FrameRun {
    /// The frame's head: the world clock advanced to the host's reading `elapsed` (`EC::WorldTimer::Advance` 0x00A35A10),
    /// the controller's switch with the host's mode parts (`SwitchMode` at 0x00641F9A), then the gate asked of the mode the
    /// switch entered (slot +0x48 at 0x00641FA8; no mode, `JZ` 0x00641FA4, runs none). `seconds` is the frame's.
    pub fn begin(
        world: &mut World,
        modes: &mut dyn crate::game_modes::game_mode_controller::FrameHost,
        elapsed: f64,
        seconds: f32,
    ) -> Self {
        world.advance_clock(elapsed);
        let switched = world.update_game_mode(modes);
        let mode = world.game_mode_controller.mode();
        Self {
            at: 0,
            runs_world: mode != crate::gui::GameMode::Invalid && mode.runs_world(),
            seconds,
            pass: None,
            updated: false,
            switched,
        }
    }

    /// The switch the frame's head made (`SwitchMode` at 0x00641F9A), none where the current mode took no request: what the
    /// host publishes at [`HostPart::Switched`].
    pub fn switched(&self) -> Option<crate::game_modes::game_mode_controller::Switch> {
        self.switched
    }

    /// Core's steps over the game, in [`FRAME`]'s order, up to the next part only the host runs, which it answers; none
    /// once the frame is over. What their scripts ran is added to `done`.
    pub fn next(&mut self, f: &mut Functions<'_>, host: &dyn CreatureHost, done: &mut Dispatched) -> Option<HostPart> {
        loop {
            if let Some(pass) = &mut self.pass {
                if let Some(part) = pass.next(f, host, done) {
                    return Some(part);
                }
                self.pass = None;
            }
            let declared = FRAME.get(self.at)?;
            self.at += 1;
            if declared.gate == Gate::Mode && !self.runs_world {
                continue;
            }
            match declared.step {
                Step::Switched => return Some(HostPart::Switched),
                Step::Client => return Some(HostPart::Client),
                Step::Projectiles => return Some(HostPart::Projectiles),
                Step::ClientParts => client_parts(f, self.seconds),
                Step::Drain => drain(f, done),
                Step::Objects => {
                    let mode = f.game.world.game_mode_controller.mode();
                    let ms = self.seconds * crate::ai::ai_slice::MS_PER_SECOND;
                    // The loading mode's pass serves all (0x0064B0C0); perception stops in a conversation, whose mode does
                    // not perceive (slot +0x4C), the creature trees rebuilt all the same (0x0064B05F).
                    let loading = mode == crate::gui::GameMode::Loading;
                    let perceives = mode != crate::gui::GameMode::Dialog;
                    self.pass = Pass::begin(f, host, ms, loading, perceives);
                    self.updated = self.pass.is_some();
                }
                Step::AreaStep => {
                    if self.updated {
                        update_step(f); // CALL 0x005FE20D
                    }
                }
                Step::ModeUpdate => mode_update(f, self.seconds),
            }
        }
    }
}

/// The objects' update of a frame past its drain (`World_Update` 0x0064B010 from 0x0064B05F) as it is walked: the frame's
/// head ([`begin`]), the updates owed since the last pass, then each object the time slice takes, a creature's update run
/// to each of its host parts.
#[derive(Debug)]
pub struct Pass {
    frame: Frame,
    owed: std::collections::VecDeque<Owed>,
    update: Option<UpdateRun>,
}

impl Pass {
    /// The pass begun ([`begin`]) with the updates owed since the last ([`take_owed`]); none where World_Update returns at
    /// its head.
    pub fn begin(
        f: &mut Functions<'_>,
        host: &dyn CreatureHost,
        ms: f32,
        loading: bool,
        perceives: bool,
    ) -> Option<Self> {
        let frame = begin(f.game.world, ms, loading, perceives, host)?;
        Some(Self {
            frame,
            owed: take_owed(f.game.world).into(),
            update: None,
        })
    }

    /// Core's parts of the pass up to the host's next part of a creature's update, which it answers; none once the levels'
    /// walk is over.
    pub fn next(&mut self, f: &mut Functions<'_>, host: &dyn CreatureHost, done: &mut Dispatched) -> Option<HostPart> {
        loop {
            if let Some(run) = &mut self.update {
                if let Some(part) = run.next(f, &self.frame, host, done) {
                    return Some(part);
                }
                self.update = None;
            }
            // The updates called out of the pass's order since the last pass, each whole, before the levels' walk.
            if let Some(owed) = self.owed.pop_front() {
                self.update = Some(UpdateRun::owed(owed));
                continue;
            }
            let id = crate::ai::ai_slice::next_creature(f.game.world)?;
            if f.game
                .world
                .get(id)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
            {
                self.update = Some(UpdateRun::at_turn(id));
            } else {
                // A placeable, a trigger, an area of effect or an item a script gave a level: its own update.
                object_update(f, &self.frame, id, done);
            }
        }
    }
}

/// A whole frame for a host whose parts need only the game (a test, a tool, the flows' scene): [`FrameRun`] walked over
/// `f`, each host part handed to `part` with the game, `modes` the switch's host. Answers what the frame's scripts ran.
pub fn walk_frame(
    f: &mut Functions<'_>,
    modes: &mut dyn crate::game_modes::game_mode_controller::FrameHost,
    elapsed: f64,
    seconds: f32,
    host: &dyn CreatureHost,
    part: &mut dyn FnMut(&mut Functions<'_>, HostPart),
) -> Dispatched {
    let mut done = Dispatched::default();
    let mut run = FrameRun::begin(f.game.world, modes, elapsed, seconds);
    while let Some(p) = run.next(f, host, &mut done) {
        part(f, p);
    }
    done
}

/// The frame's head after the drain (`World_Update` 0x0064B010, from 0x0064B05F): perception's creature trees rebuilt, in
/// every mode (perception's own frame is made only where `perceives` asks: not in a conversation, whose mode does not
/// perceive), then the time slice's pass opened ([`crate::ai::ai_slice::begin_frame`]). The host then takes the creatures with
/// [`crate::ai::ai_slice::next_creature`] and runs each one's update. None where the world does not update this frame (held,
/// paused, a mode without the world pass): no creature is taken.
pub fn begin(
    world: &mut World,
    frame_ms: f32,
    loading: bool,
    perceives: bool,
    host: &dyn CreatureHost,
) -> Option<Frame> {
    // The hold byte (app+0x100) returns the whole function before the trees are rebuilt (`JNZ` 0x0064B027).
    if world.world_held() {
        return None;
    }
    // The areas' x lists kept to where their objects stand, as each move would have carried them.
    world.carry_areas_by_x();
    let view = |w: &World, a: u32, b: u32| host.views(w, a, b);
    let rooms = |w: &World, id: u32| host.rooms_seen(w, id);
    let perception = if perceives {
        crate::game::combat::perception::begin_perception(world, &view, &rooms)
    } else {
        crate::world::area::creature_tree::rebuild_creature_trees(world, &view, &rooms);
        None
    };
    crate::ai::ai_slice::begin_frame(world, frame_ms, loading).then_some(Frame { frame_ms, perception })
}

/// A creature's turn: whose it is, and which parts of `CCCreature::Update` (0x006BE4B0) run for it, decided once at the
/// update's head ([`turn_of`]). This is the one place that decides: the core's parts and the host's per-creature systems run
/// as it says and test none of its conditions again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    pub id: u32,
    /// The update's ambient flag (`[ESP+0x17]`, set at 0x006BE5F4): not in the party (0x006BE55F) and AMBIENT_SYSTEM_STATE's
    /// ENABLED bit (0x006BE5EC). The ambient branch runs, and the twitch's first call (0x006BE6D2).
    pub ambient: bool,
    /// The `Combatant` (+0xBD4) = 0 block (0x006BE77F): perception (0x006BE786).
    pub combatant_block: bool,
    /// Inside it, the statue (+0xC94) = 0 block (0x006BE7A9): the party byte to the rings, the party's update, the twitch's
    /// second call.
    pub statue_block: bool,
    /// The controlled creature (0x006BE575, `GetControlledCreatureId` against its own id), whose statue block runs the
    /// party's update (0x006BE876).
    pub controlled: bool,
}

impl Turn {
    /// The twitch's first call, after the ambient branch (0x006BE6D2).
    pub fn twitch_in_ambient(&self) -> bool {
        self.ambient
    }

    /// The twitch's second call, at the statue block's end where the ambient flag is clear (0x006BE87B, 0x006BE884).
    pub fn twitch_in_statue_block(&self) -> bool {
        self.statue_block && !self.ambient
    }

    /// The party's update (`CCParty::Update` 0x00630F60, CALL at 0x006BE876): the controlled creature's statue block.
    pub fn party_update(&self) -> bool {
        self.statue_block && self.controlled
    }
}

/// The head of `CCCreature::Update` (0x006BE4B0): `None` where it returns at once and nothing of it runs (0x006BE4D9 the
/// active byte +0x2C5, 0x006BE4F0 no mode controller, 0x006BE51C a participant of the conversation playing, and a creature
/// the pass did not take: [`crate::game::creature_update::updates`]); else its [`Turn`], the blocks decided in the function's order.
pub fn turn_of(world: &World, id: u32) -> Option<Turn> {
    crate::game::creature_update::updates(world, id).then(|| blocks(world, id))
}

/// The blocks of an update that is past its head, in the function's order.
fn blocks(world: &World, id: u32) -> Turn {
    let creature = world.creature(id);
    let combatant_block = creature.is_none_or(|c| c.profile.combatant == 0); // 0x006BE77F `CMP [ESI+0xBD4], 0`
    Turn {
        id,
        ambient: crate::game::creature_update::ambient_branch(world, id),
        combatant_block,
        statue_block: combatant_block && creature.is_none_or(|c| !c.statue.is_statue), // 0x006BE7A9 `CMP byte [ESI+0xC94], 0`
        controlled: crate::game::party::selection::controlled(world) == id,
    }
}

/// A creature's update called out of the pass's order, as it stood at the call ([`update_out_of_turn`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Owed {
    pub id: u32,
    /// What its `ObjectTimer` read at the call (+8, 0x006BE59A): the milliseconds since its last update, the time a
    /// conversation held it included.
    pub ms: f32,
    /// Whether the mode at the call perceives (its slot +0x4C, asked at 0x006BE786): the dialogue mode does not.
    pub perceives: bool,
}

/// `CCCreature::Update` (0x006BE4B0) called on a creature directly, through its slot 0x15C, and not by the pass
/// (`Conversation::SendAmbientContinue` 0x007F26F0 at 0x007F27B3). Its head is asked here, at the call: nothing for a
/// creature that is not active (+0x2C5, 0x006BE4D9) or, in the dialogue mode, one `GameModeDialog::IsParticipant` names
/// (0x006BE51C), which names none while the conversation is deleted or the mode left: a participant released as its
/// conversation ends is updated, one released between two lines is not. The AI level lists and the time slice are the
/// pass's and are not asked. Past the head the creature's `ObjectTimer` is read and set (0x006BE58D): the update is given
/// all the time since its last one, and the pass's next counts from here.
///
/// The update itself is owed to the world pass, whose hosts hold its parts (the twitch, the approach timer, the commands'
/// step): it runs whole at the head of the next pass ([`take_owed`]), not inside the call.
pub fn update_out_of_turn(world: &mut World, id: u32) {
    use crate::gui::GameMode;
    if !world
        .get(id)
        .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        || !world.activity(id).is_some_and(|a| a.active)
    {
        return;
    }
    let dialogue = world.game_mode_controller.mode() == GameMode::Dialog;
    if dialogue && world.is_participant(id) {
        return;
    }
    let ms = world.slice.object_timer_update(id);
    world.owed_updates.push(Owed {
        id,
        ms,
        perceives: !dialogue,
    });
}

/// The parts of the frame that only the host can run (its bodies, their movement and animation, its level's rays, its
/// commands' bodies), at which [`FrameRun::next`] stops, in the frame's order: the three of the frame's own steps, then a
/// creature's update's, each with the creature's [`Turn`] ([`UpdateRun::next`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostPart {
    /// What the switch's Leave and Enter asked of the host's bodies (0x00641F9A): the dialogue's entry acts, a release's
    /// clip, the party after a conversation (`GameModeDialog::Leave` 0x006910D0 at 0x006911B2).
    Switched,
    /// The client pass's walk of the shown objects as the host holds them (`ClientAIMaster::Update` 0x0064A2D0, slot
    /// +0x160 at 0x0064A463): the clip events' hand-out, the movement and its blocked tick, the tilt, the look-at, the fade.
    Client,
    /// The projectiles' flight over the host's level (`CProjectileManager::Update` 0x00679D20, the client pass's last call).
    Projectiles,
    /// The idle twitch (`UpdateIdleTwitch` 0x006AB6E0): after the ambient branch where the update's ambient flag is set
    /// (0x006BE6D2), at the statue block's end where it is clear (0x006BE884).
    Twitch(Turn),
    /// The host's part of the statue block, after the melee rings: the approach timer (`TickApproachTimer` 0x006A2D10) and,
    /// for the controlled creature, the party's update (`CCParty::Update` 0x00630F60 at 0x006BE876).
    Statue(Turn),
    /// The commands' step past its head (`StepCommands` 0x0073D320 at 0x006BE958): the command carried out.
    Step(Turn),
}

/// Where a creature's update stands between two of the host's parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Its head and the ambient branch are to run.
    Head,
    /// The effects, the corpse, perception and the statue block are to run.
    Effects,
    /// The statue block's host part has run; the twitch's second place is next.
    StatueEnd,
    /// The heartbeat and the head of the commands' step are to run.
    Heartbeat,
    /// Its step has run, or its head returned.
    Over,
}

/// One creature's update (`CCCreature::Update` 0x006BE4B0) as it runs: the core's parts in the exe's order, stopping at each
/// part the host runs ([`HostPart`]). The update's order is written here and nowhere else: the host calls
/// [`UpdateRun::next`] and runs the part it answers until it answers none.
#[derive(Clone, Copy, Debug)]
pub struct UpdateRun {
    id: u32,
    owed: Option<Owed>,
    turn: Option<Turn>,
    stage: Stage,
}

impl UpdateRun {
    /// A creature's update at its turn of the pass ([`crate::ai::ai_slice::next_creature`]).
    pub fn at_turn(id: u32) -> Self {
        Self {
            id,
            owed: None,
            turn: None,
            stage: Stage::Head,
        }
    }

    /// An update called out of the pass's order ([`update_out_of_turn`]), run whole at the head of the next pass with the
    /// time and the mode it was called with.
    pub fn owed(owed: Owed) -> Self {
        Self {
            id: owed.id,
            owed: Some(owed),
            turn: None,
            stage: Stage::Head,
        }
    }

    /// The creature updated.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// Its turn, decided at its head: none before the first [`UpdateRun::next`], or where the head returned.
    pub fn turn(&self) -> Option<Turn> {
        self.turn
    }

    /// The core's parts of the update up to the host's next part, which it answers; none once the update is over, an owed
    /// update then handed back to the pass. What the scripts the parts ran did is logged in `done`.
    pub fn next(
        &mut self,
        f: &mut Functions<'_>,
        frame: &Frame,
        host: &dyn CreatureHost,
        done: &mut Dispatched,
    ) -> Option<HostPart> {
        loop {
            match (self.stage, self.turn) {
                (Stage::Head, _) => {
                    self.turn = match &self.owed {
                        Some(owed) => owed_part(f, frame, owed, done),
                        None => ambient_part(f, frame, self.id, done), // CALL 0x0064B169
                    };
                    self.stage = if self.turn.is_some() {
                        Stage::Effects
                    } else {
                        Stage::Over
                    };
                    if let Some(turn) = self.turn.filter(Turn::twitch_in_ambient) {
                        return Some(HostPart::Twitch(turn));
                    }
                }
                (Stage::Effects, Some(turn)) => {
                    match &self.owed {
                        Some(owed) => owed_statue_block(f, frame, owed, turn, host),
                        None => statue_block(f, frame, turn, host),
                    }
                    self.stage = Stage::StatueEnd;
                    if turn.statue_block {
                        return Some(HostPart::Statue(turn));
                    }
                }
                (Stage::StatueEnd, Some(turn)) => {
                    self.stage = Stage::Heartbeat;
                    if turn.twitch_in_statue_block() {
                        return Some(HostPart::Twitch(turn));
                    }
                }
                (Stage::Heartbeat, Some(turn)) => {
                    after_statue_block(f, frame, self.id, done);
                    self.stage = Stage::Over;
                    return Some(HostPart::Step(turn));
                }
                (Stage::Effects | Stage::StatueEnd | Stage::Heartbeat, None) | (Stage::Over, _) => {
                    if let Some(owed) = self.owed.take() {
                        end_owed(f.game.world, &owed);
                    }
                    self.stage = Stage::Over;
                    return None;
                }
            }
        }
    }
}

/// The updates called out of the pass's order since the last pass ([`update_out_of_turn`]), in the order they were called:
/// the host runs each whole ([`UpdateRun::owed`]) once the pass is begun and before it takes its first creature.
pub fn take_owed(world: &mut World) -> Vec<Owed> {
    std::mem::take(&mut world.owed_updates)
}

/// [`ambient_part`] of an owed update: its blocks decided (the head was passed at the call; `None` only for a creature gone
/// or made inactive since), the creature due with the time its timer read at the call, then the ambient branch.
fn owed_part(f: &mut Functions<'_>, frame: &Frame, owed: &Owed, done: &mut Dispatched) -> Option<Turn> {
    let id = owed.id;
    if !f
        .game
        .world
        .get(id)
        .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        || !f.game.world.activity(id).is_some_and(|a| a.active)
    {
        return None;
    }
    f.game.world.slice.begin_out_of_turn(id, owed.ms);
    let turn = blocks(f.game.world, id);
    if turn.ambient
        && let Some(scripts) = f.game.scripts.as_deref_mut()
    {
        crate::game::creature_update::ambient(f.game.world, scripts, f.game.tables, id, frame.frame_ms, done);
    }
    Some(turn)
}

/// [`statue_block`] of an owed update: perception only where the mode at the call perceived.
fn owed_statue_block(f: &mut Functions<'_>, frame: &Frame, owed: &Owed, turn: Turn, host: &dyn CreatureHost) {
    let perception = frame.perception.as_ref().filter(|_| owed.perceives);
    statue_block_with(f, frame.frame_ms, perception, turn, host);
}

/// An owed update is over: the creature is the pass's again, to be taken at its own turn with the time since the call.
fn end_owed(world: &mut World, owed: &Owed) {
    world.slice.end_out_of_turn(owed.id);
}

/// The head of a creature's update at its turn (V8b): its [`Turn`] decided ([`turn_of`]; with `None` the update returns and
/// none of its parts runs, the host's included), then the ambient branch where the flag is set
/// ([`crate::game::creature_update::ambient`], its AMBIENT_CONTINUE run at once, logged in `done`). The host's twitch follows where
/// the flag is set (0x006BE6D2), before the effects.
fn ambient_part(f: &mut Functions<'_>, frame: &Frame, id: u32, done: &mut Dispatched) -> Option<Turn> {
    let turn = turn_of(f.game.world, id)?;
    if turn.ambient
        && let Some(scripts) = f.game.scripts.as_deref_mut()
    {
        crate::game::creature_update::ambient(f.game.world, scripts, f.game.tables, id, frame.frame_ms, done);
    }
    Some(turn)
}

/// The update of one creature from its effects through the statue block's melee rings (V8c to V8f), at its turn: each block
/// run as its [`Turn`] says, the parts testing none of its conditions.
fn statue_block(f: &mut Functions<'_>, frame: &Frame, turn: Turn, host: &dyn CreatureHost) {
    statue_block_with(f, frame.frame_ms, frame.perception.as_ref(), turn, host);
}

/// [`statue_block`] with the frame's milliseconds and the perception's frame the update runs with (none where its mode does
/// not perceive).
fn statue_block_with(
    f: &mut Functions<'_>,
    ms: f32,
    perception: Option<&PerceptionFrame>,
    turn: Turn,
    host: &dyn CreatureHost,
) {
    let id = turn.id;
    // V8c: the effects (0x007A1800, from 0x006BE6F2) and the pending effect (0x006BE6FF-0x006BE76F).
    crate::game::effects::age::age_effects(&mut f.game, id);
    if let Some(data) = f.game.tables {
        let playing = f.game.world.playing(id);
        crate::game::effects::animation::pending_effect(f.game.world, id, data, playing);
    }
    // V8d: a hidden corpse (0x006BE771).
    crate::game::combat::decay::decay_corpse_hidden(&mut f.game, id, crate::ai::ai_slice::secs_of_ms(ms));
    // V8e: perception in the Combatant block (0x006BE786, the mode's slot +0x4C).
    if turn.combatant_block
        && let Some(perception) = perception
    {
        let view = |w: &World, a: u32, b: u32| host.views(w, a, b);
        let sight = |w: &World, a: u32, b: u32| host.sees(w, a, b);
        let rooms = |w: &World, id: u32| host.rooms_seen(w, id);
        let senses = crate::game::combat::perception::Senses {
            view: &view,
            rooms: &rooms,
            sight: &sight,
        };
        crate::game::combat::perception::perceive_one(f.game.world, perception, id, f.game.tables(), senses);
    }
    if !turn.statue_block {
        return;
    }
    // V8f: the statue block (0x006BE7A9): the party byte (0x006BE7E8), the threat table (0x006BE7EE), the roam check
    // (0x006BE7FA), ClearTargetIfGone (0x006BE805), regeneration (0x006BE829), the rings (0x006BE853).
    crate::game::creature_update::statue_party_byte(f.game.world, id);
    crate::game::combat::threat::threat_update(&mut f.game, id, ms);
    crate::game::creature_update::check_roam_distance(f.game.world, id, ms);
    crate::game::combat::combat_data::clear_creatures_target_if_gone(f.game.world, id);
    crate::world::properties::regeneration::regenerate_one(&mut f.game, id, crate::ai::ai_slice::secs_of_ms(ms));
    crate::game::combat::melee_ring::refresh_melee_ring(
        f.game.world,
        f.game.tables(),
        id,
        crate::game::combat::melee_ring::Walls::WalkGrid,
    );
}

/// The end of one creature's update after the host's part of the statue block (the party's update, then the twitch where the
/// ambient flag is clear, 0x006BE884): the heartbeat (V8g, 0x006BE889), then the head of its commands' step (V8h,
/// `CCObject::StepCommands` 0x0073D320 at 0x006BE958): a command whose sub-actions a past step finished ends in success, its
/// COMMAND_COMPLETE run at once ([`crate::scripting::events::end_finished_command`]), so the objects after it see what its handler did. The
/// host's command step follows.
fn after_statue_block(f: &mut Functions<'_>, frame: &Frame, id: u32, done: &mut Dispatched) {
    crate::game::creature_update::heartbeat(f.game.world, id, frame.frame_ms);
    crate::scripting::events::end_finished_command(f.game.world, id);
    done.absorb(f.game.world.take_delivered_now()); // what the end's COMMAND_COMPLETE ran, for the pass's record
}

/// The update of an object of level 0 that is no creature, at its turn: a placeable's (`CCPlaceable::Update` 0x0074DA40: its
/// `ObjectTimer`, its room while it has none, its effects holder (+0x70, slot +0x10), then `StepCommands`; its tail, the
/// item location's dirty byte at 0x0074DA8E and the jump to its slot +4 at 0x0074DA9B, runs nothing: the location is the
/// `ItemRepository` that `InitFields` 0x0074EA90 alone puts at +0x678, whose vtable 0x00B26558 holds `Stub::NoOp`
/// 0x005BDCF0 there), a trigger's
/// (`CCTrigger::Update` 0x00798DB0: its `ObjectTimer`, then `StepCommands`), an item's a script gave a level
/// (`CCItem::Update` 0x00752B40: its `ObjectTimer`, its effects holder, then `StepCommands`) or an area of effect's
/// ([`crate::game::combat::aoe::update_area_of_effect`], then `StepCommands`). The step's head ends a finished command
/// ([`crate::scripting::events::end_finished_command`]), then the rest of the step with no body
/// ([`crate::game::carry_out::step_object_commands`]).
pub fn object_update(f: &mut Functions<'_>, frame: &Frame, id: u32, done: &mut Dispatched) {
    use crate::world::state::object::ObjectType;
    match f.game.world.get(id).map(|o| o.kind) {
        Some(ObjectType::Placeable) => {
            // Its turn toward the angle `SetFacingAngle` was given (`UpdateTurn` 0x0074CE50, called by `CCPlaceable::AIUpdate`
            // 0x0074D8C0 at 0x0074DA28 with the frame's seconds; the exe's is the client pass's, here the object's own turn; the
            // rest of that update is `placeable_ai_update`, the app's client pass).
            crate::world::objects::placeables::placeable_update_turn(
                f.game.world,
                f.game.tables,
                id,
                (f64::from(frame.frame_ms) * crate::ai::ai_slice::SECONDS_PER_MS) as f32,
            );
            crate::game::effects::age::age_effects(&mut f.game, id)
        }
        // Its effects holder (+0x70 slot +0x10, 0x007E4C43), the placeable's call, after the duration's countdown; an area of
        // effect whose duration is used up has destroyed itself and returned before it and the step.
        Some(ObjectType::AreaOfEffect) => {
            if !crate::game::combat::aoe::update_area_of_effect(&mut f.game, id, frame.frame_ms) {
                return;
            }
            crate::game::effects::age::age_effects(&mut f.game, id);
        }
        // An item's update (`CCItem::Update` 0x00752B40): its `ObjectTimer` (0x00752B54), its effects holder (+0x70 slot
        // +0x10, `UpdateEffects` 0x007A1800, CALL at 0x00752B62), then `StepCommands` (0x00752B68).
        Some(ObjectType::Item) => crate::game::effects::age::age_effects(&mut f.game, id),
        // A trigger's update has no effects holder call (`CCTrigger::Update` 0x00798DB0: `ObjectTimer`, `StepCommands`).
        _ => {}
    }
    crate::scripting::events::end_finished_command(f.game.world, id);
    done.absorb(f.game.world.take_delivered_now()); // what the end's COMMAND_COMPLETE ran, for the pass's record
    let update_ms = f.game.world.update_ms(id, frame.frame_ms);
    crate::game::carry_out::step_object_commands(f.game.world, f.game.tables(), id, update_ms);
}

/// What `CSAreaList::UpdateStep` (0x006FA700) does of the area step, called by `CCModule::UpdateAreaList` at the end of
/// the world update: the cursor (`CSAreaList` +0xC4) in the current list's entries, in their read order
/// ([`World::current_list_entries`]), updates that entry's area (`GetAreaById` at 0x006FA75E, then
/// `CCArea::UpdateTimerAndEffects`: its effects holder's update; an entry whose area is not there, 0x006FA766 taken, is
/// passed over), the cursor moves on and the step answers true; a cursor out of range goes back to 0 and the step answers
/// false (where the module's own `ObjectTimer::Update` follows, which keeps only a clock). One entry a frame.
/// A new list's cursor starts at 0 (its constructor, 0x006FBEA7): [`World::enter`] zeroes it as a list is made.
///
/// Left to other code: the head of the function (0x006FA703-0x006FA711), the list's scripts run on its first step
/// (`RunPRCScripts` 0x006FA480, +0xDC set after), is `vm::list_scripts::run_due`, which `vm::events::dispatch` calls
/// where that first step falls in an area's load (after PRELOADEXIT, before POSTLOADEXIT: the load machine's step 5,
/// 0x006C915E), since Paragon's load is those events and not the exe's machine. Left out: the negative cursor's exit
/// (0x006FA748), which no code makes (the cursor is only zeroed or incremented: 0x006FBEA7, 0x006FA76F, 0x006FA77D).
pub fn update_step(f: &mut Functions<'_>) -> bool {
    let cursor = f.game.world.area_cursor;
    let Some(tag) = f.game.world.current_list_entries().get(cursor).map(|t| (*t).to_owned()) else {
        f.game.world.area_cursor = 0; // 0x006FA77D
        return false;
    };
    if let Some(area) = crate::world::transition::area_named(f.game.world, &tag) {
        crate::game::effects::age::age_area_effects(&mut f.game, area); // CALL 0x006FA76A
    }
    f.game.world.area_cursor = cursor + 1;
    true
}

/// The objects' update of a frame alone (steps 7 to 10 of the module's head) for a host with no parts of its own (a test,
/// a tool): [`Pass`] walked, `step` standing for the host's command step, then the area list's step.
pub fn update_creatures(
    f: &mut Functions<'_>,
    frame_ms: f32,
    loading: bool,
    host: &dyn CreatureHost,
    step: &mut dyn FnMut(&mut Functions<'_>, u32),
) -> Dispatched {
    let mut done = Dispatched::default();
    let perceives = f.game.world.game_mode_controller.mode() != crate::gui::GameMode::Dialog;
    let Some(mut pass) = Pass::begin(f, host, frame_ms, loading, perceives) else {
        return done;
    };
    while let Some(part) = pass.next(f, host, &mut done) {
        if let HostPart::Step(turn) = part {
            step(f, turn.id);
        }
    }
    // The module's area step follows the levels' walk (`CCModule::UpdateAreaList`, its CALL of UpdateStep at 0x005FE20D).
    update_step(f); // CALL 0x005FE20D
    done
}

#[cfg(test)]
mod contract_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec2;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    fn creature(w: &mut World, tag: &str, level: i32) -> u32 {
        let area = w.place(w.hero()).unwrap().area;
        let id = w.add(ObjectType::Creature, tag, "", area, Vec3::ZERO);
        w.activity_mut(id).unwrap().active = true;
        crate::ai::ai_level::store_ai_level(w, id, level);
        id
    }

    /// Fixture: an area cursor off the start of the module's list, so a step of the list is seen (no list here: the step
    /// past its end puts the cursor back to 0, 0x006FA77D).
    const CURSOR_OFF_START: usize = 1;

    /// `World_Update` (0x0064B010) tests the app's hold byte (+0x100) first and returns (`JNZ` 0x0064B027): with the world
    /// held in a mode that runs the world, no object is updated and the module's area list does not step.
    #[test]
    fn world_update_0x0064b010_does_nothing_while_the_world_is_held() {
        let mut w = World::default();
        let c = creature(&mut w, "c", 1);
        w.switch_mode_at_once(crate::gui::GameMode::Explore, true);
        w.switch_mode_at_once(crate::gui::GameMode::Cutscene, true);
        // The hold byte alone: the mode put back to one that runs the world, the cut's hold kept.
        w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Explore);
        assert!(w.world_held(), "fixture: held");
        w.area_cursor = CURSOR_OFF_START;
        let mut stepped = Vec::new();
        update_creatures(
            &mut crate::scripting::delivery::functions(&mut w),
            16.0,
            false,
            &OpenHost,
            &mut |_, id| stepped.push(id),
        );
        assert!(stepped.is_empty(), "{stepped:?}");
        assert!(w.update_skipped(c));
        assert_eq!(w.area_cursor, CURSOR_OFF_START, "the area list did not step");
    }

    /// `World_Update` (0x0064B010) steps the module's area list once after the levels' walk (`JMP 0x005FE200` at
    /// 0x0064B203): while the objects update, the list has not stepped; after them, it has.
    #[test]
    fn world_update_0x0064b010_steps_the_area_list_after_the_levels() {
        let mut w = World::default();
        let c = creature(&mut w, "c", 0);
        w.area_cursor = CURSOR_OFF_START;
        let mut during = Vec::new();
        update_creatures(
            &mut crate::scripting::delivery::functions(&mut w),
            16.0,
            false,
            &OpenHost,
            &mut |f, id| during.push((id, f.game.world.area_cursor)),
        );
        assert!(during.contains(&(c, CURSOR_OFF_START)), "{during:?}");
        assert!(during.iter().all(|(_, cursor)| *cursor == CURSOR_OFF_START));
        assert_eq!(w.area_cursor, 0, "stepped once, past the end of no list");
    }

    /// The order of the frame is each creature whole, level 4 to 0 (World_Update 0x0064B010): a creature's step runs before
    /// the next creature's update begins, so the next one's update sees what the step did. A's step kills C: C's own step
    /// never runs in the frame (the host's step skips the dead), and B's `ClearTargetIfGone` (0x007C3490, in B's statue
    /// block, after A's step) clears B's target on C in the same frame.
    #[test]
    fn a_creature_killed_by_an_earlier_step_does_not_step_and_its_attackers_see_it_dead() {
        let mut w = World::default();
        let a = creature(&mut w, "a", 4);
        let b = creature(&mut w, "b", 3);
        let c = creature(&mut w, "c", 1);
        crate::test_support::creature_data_mut(w.get_mut(b).unwrap())
            .combat
            .set_attack_target(Some(c));
        let mut stepped = Vec::new();
        let mut f = crate::scripting::delivery::functions(&mut w);
        update_creatures(&mut f, 16.0, false, &OpenHost, &mut |f, id| {
            if f.game.world.creature_dead(id) || id == f.game.world.hero() {
                return;
            }
            stepped.push(id);
            if id == a {
                f.game.world.set_dead_for_test(c, true);
            }
        });
        assert_eq!(stepped, [a, b], "the dead creature's step does not run");
        assert_eq!(
            crate::test_support::creature_data(w.get(b).unwrap())
                .combat
                .attack_target(),
            None,
            "B saw C dead in the same frame"
        );
    }

    /// A creature past the budget is untouched in every respect this frame: its update's parts do not run (here its
    /// heartbeat's clock does not move) and its step is not called; next frame it runs right after its level's always-run
    /// first creature, from the cursor (LevelList::NextObject 0x0064AC10, +0x10).
    #[test]
    fn a_creature_past_the_budget_is_untouched_and_runs_next_frame() {
        let mut w = World::default();
        let clock = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
        let c = clock.clone();
        w.slice.set_clock(move || c.load(std::sync::atomic::Ordering::Relaxed));
        let ids: Vec<u32> = (0..9).map(|i| creature(&mut w, &format!("w{i}"), 1)).collect();
        for id in &ids {
            crate::test_support::creature_data_mut(w.get_mut(*id).unwrap()).heartbeat = Some(1000.0);
        }
        let frame = |w: &mut World| {
            let mut stepped = Vec::new();
            let mut f = crate::scripting::delivery::functions(w);
            update_creatures(&mut f, 16.0, false, &OpenHost, &mut |f, id| {
                if id == f.game.world.hero() {
                    return;
                }
                stepped.push(id);
                // Each update costs 50 us of level 1's 192: four fit.
                clock.fetch_add(50, std::sync::atomic::Ordering::Relaxed);
            });
            stepped
        };
        frame(&mut w);
        let first = frame(&mut w);
        assert_eq!(first.len(), 4);
        let left: Vec<u32> = ids.iter().copied().filter(|i| !first.contains(i)).collect();
        for id in &left {
            assert_eq!(
                crate::test_support::creature_data(w.get(*id).unwrap())
                    .timers
                    .heartbeat_s,
                0.0,
                "{id} was not updated"
            );
        }
        let second = frame(&mut w);
        assert!(left.contains(&second[0]) && !first.contains(&second[0]));
    }

    /// A placeable is in AI level 0's list from its making (`CCPlaceable::InitFields`, `SetAILevel(this, 0)` at 0x0074EF7A) and
    /// runs its own update at its turn (`CCPlaceable::Update` 0x0074DA40): a command of it that a past step finished ends at
    /// its step's head, and an effect whose time is up ends then, not before its turn.
    #[test]
    fn a_placeable_updates_in_level_zero_its_finished_command_ending_at_its_turn() {
        let mut w = World::default();
        let area = w.place(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "lever", "", area, Vec3::ZERO);
        w.activity_mut(p).unwrap().active = true;
        w.orders_mut(p)
            .unwrap()
            .commands
            .push_back(crate::game::commands::CommandData {
                kind: crate::game::commands::WAIT,
                ..Default::default()
            });
        w.start_next(p, &crate::game::NoTables);
        w.complete(p, crate::game::commands::SUCCESSFUL);
        w.step += 1;
        let mut f = crate::scripting::delivery::functions(&mut w);
        update_creatures(&mut f, 16.0, false, &OpenHost, &mut |_, _| {});
        assert_eq!(w.slice.list(0), &[p], "the placeable is level 0's");
        assert!(
            w.orders(p).unwrap().current.is_none(),
            "its finished command ended at its turn"
        );
    }

    /// An active placeable in the hero's area.
    fn placeable(w: &mut World) -> u32 {
        let area = w.place(w.hero()).unwrap().area;
        let p = w.add(ObjectType::Placeable, "chest", "", area, Vec3::ZERO);
        w.activity_mut(p).unwrap().active = true;
        p
    }

    /// One frame of `ms` milliseconds with no scripts.
    fn frame(w: &mut World, ms: f32) {
        let mut f = crate::scripting::delivery::functions(w);
        update_creatures(&mut f, ms, false, &OpenHost, &mut |_, _| {});
    }

    /// `CCCreature::Update` (0x006BE4B0) called on a creature directly (`Conversation::SendAmbientContinue` 0x007F26F0 at
    /// 0x007F27B3) is a whole update of its own, its commands' step included (0x006BE958), given the time its `ObjectTimer`
    /// read at the call (0x006BE58D): the frames a conversation held the creature. It is not the pass's turn: the pass
    /// then updates the creature again at its own turn, with the time since the call.
    #[test]
    fn update_0x006be4b0_called_out_of_turn_runs_whole_with_the_held_time_before_the_pass_takes_the_creature() {
        let mut w = World::default();
        w.slice.set_clock(|| 0);
        let c = creature(&mut w, "c", 1);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap()).heartbeat = Some(1000.0);
        for _ in 0..2 {
            frame(&mut w, 16.0);
        }
        let before = crate::test_support::creature_data(w.get(c).unwrap()).timers.heartbeat_s;
        w.frozen.insert(c);
        for _ in 0..5 {
            frame(&mut w, 16.0);
        }
        w.frozen.clear();
        assert_eq!(
            crate::test_support::creature_data(w.get(c).unwrap()).timers.heartbeat_s,
            before,
            "held: no update"
        );
        crate::conversation::scene_objects::send_ambient_continue(
            &mut crate::scripting::delivery::functions(&mut w).game,
            c,
        );
        let mut stepped = Vec::new();
        update_creatures(
            &mut crate::scripting::delivery::functions(&mut w),
            16.0,
            false,
            &OpenHost,
            &mut |f, id| stepped.push((id, f.game.world.update_ms(id, 0.0))),
        );
        assert_eq!(stepped.first(), Some(&(c, 80.0)), "first, with the five frames held");
        let own: Vec<f32> = stepped.iter().filter(|(id, _)| *id == c).map(|(_, ms)| *ms).collect();
        assert_eq!(own, [80.0, 16.0], "then its turn of the pass, counted from the call");
        // The heartbeat's clock (+0xC9C) counted both updates' seconds (0x006BE89C).
        let counted = before + crate::ai::ai_slice::secs_of_ms(80.0) + crate::ai::ai_slice::secs_of_ms(16.0);
        assert_eq!(
            crate::test_support::creature_data(w.get(c).unwrap()).timers.heartbeat_s,
            counted
        );
        assert!(take_owed(&mut w).is_empty(), "run once");
    }

    /// Fixture: a scripted effect type, one with no native remove handler, so its end raises REMOVE_EFFECT.
    const SCRIPTED_EFFECT: i32 = 1100;

    /// `CCPlaceable::Update` (0x0074DA40) runs `ObjectTimer::Update` (0x006FA1D0) on its own timer first and always (CALL at
    /// 0x0074DA54): the first update only sets the timer (0 ms), and each later one is given the milliseconds since the
    /// placeable's own last update.
    #[test]
    fn update_0x0074da40_the_first_update_sets_the_timer_and_the_next_are_given_the_time_since() {
        let mut w = World::default();
        w.slice.set_clock(|| 0);
        let p = placeable(&mut w);
        let mut given = Vec::new();
        for ms in [16.0, 100.0, 40.0] {
            frame(&mut w, ms);
            given.push(w.update_ms(p, 0.0));
        }
        assert_eq!(given, [0.0, 100.0, 40.0]);
    }

    /// `CCPlaceable::Update` (0x0074DA40) updates its effects holder on every update (+0x70 slot +0x10, `UpdateEffects`
    /// 0x007A1800, CALL at 0x0074DA72): a timed effect stays while its time is not up and ends at the placeable's first turn
    /// after it is.
    #[test]
    fn update_0x0074da40_a_timed_effect_ends_at_the_placeables_turn_once_its_time_is_up() {
        let mut w = World::default();
        w.slice.set_clock(|| 0);
        let p = placeable(&mut w);
        let ends = w.clock().now + 10.0;
        w.effects_mut(p).unwrap().push(crate::game::effects::EffectData {
            id: 1,
            kind: SCRIPTED_EFFECT,
            duration_type: crate::game::effects::DURATION_TEMPORARY,
            duration_ms: 10000,
            ..Default::default()
        });
        frame(&mut w, 16.0);
        assert_eq!(w.effects(p).unwrap().len(), 1, "its time is not up");
        w.clock_mut().now = ends + 1.0;
        assert_eq!(w.effects(p).unwrap().len(), 1, "not before its turn");
        frame(&mut w, 16.0);
        assert!(w.effects(p).unwrap().is_empty(), "ended at its turn");
    }

    /// `CCPlaceable::Update` (0x0074DA40) updates the effects holder (0x0074DA72) before it steps the commands (0x0074DA78):
    /// the REMOVE_EFFECT of an effect whose time is up runs while the command a past step finished is still the current one,
    /// and the command ends after it, in the same update.
    #[test]
    fn update_0x0074da40_the_effects_end_before_the_finished_command_does() {
        use crate::scripting::commands::names::{GET_COMMAND_TYPE, GET_CURRENT_COMMAND, INT_TO_STRING, PRINT_STRING};
        use crate::scripting::machine::{Op, Script};
        use crate::scripting::value::Value;
        use std::sync::Arc;
        /// The placeable's script: PrintString(IntToString(GetCommandType(GetCurrentCommand(OBJECT_SELF))), 0).
        struct Handler(Arc<Script>);
        impl crate::scripting::events::Scripts for Handler {
            fn load(&mut self, name: &str) -> Option<Arc<Script>> {
                (name == "chest_events").then(|| self.0.clone())
            }
        }
        let action = |command, args| Op::Action { command, args };
        let mut scripts = Handler(Arc::new(Script::assemble(
            "chest_events",
            vec![
                Op::Const(Value::Int(0)),
                Op::SelfObject,
                action(GET_CURRENT_COMMAND, 1),
                action(GET_COMMAND_TYPE, 1),
                action(INT_TO_STRING, 1),
                action(PRINT_STRING, 2),
                Op::Retn,
            ],
        )));
        let mut w = World::default();
        w.slice.set_clock(|| 0);
        let p = placeable(&mut w);
        w.script_state_mut(p).unwrap().script = "chest_events".into();
        w.effects_mut(p).unwrap().push(crate::game::effects::EffectData {
            id: 1,
            kind: SCRIPTED_EFFECT,
            duration_type: crate::game::effects::DURATION_TEMPORARY,
            ..Default::default()
        });
        w.add_command(
            p,
            crate::game::commands::CommandData {
                kind: crate::game::commands::WAIT,
                ..Default::default()
            },
        );
        assert!(w.start_next(p, &crate::game::NoTables).is_some());
        w.complete(p, crate::game::commands::SUCCESSFUL);
        w.step += 1;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.scripts = Some(&mut scripts);
        update_creatures(&mut f, 16.0, false, &OpenHost, &mut |_, _| {});
        assert_eq!(
            f.game.printed().first(),
            Some(&crate::game::commands::WAIT.to_string()),
            "the REMOVE_EFFECT ran with the command still current: {:?}",
            f.game.printed()
        );
        assert!(w.effects(p).unwrap().is_empty(), "the effect ended");
        assert!(w.orders(p).unwrap().current.is_none(), "then the command did");
    }

    /// The tail of `CCPlaceable::Update` (0x0074DA7D-0x0074DA9B) runs nothing: the item location at +0x678 is the
    /// `ItemRepository` `InitFields` (0x0074EA90) puts there, and slot +4 of its vtable 0x00B26558, jumped to when its dirty
    /// byte is set, is `Stub::NoOp` (0x005BDCF0). A placeable that holds an item is updated with its items as they were and
    /// nothing sent to it.
    #[test]
    fn update_0x0074da40_the_tail_leaves_a_placeables_items_as_they_were() {
        let mut w = World::default();
        w.slice.set_clock(|| 0);
        let p = placeable(&mut w);
        let area = w.place(p).unwrap().area;
        let item = w.add(ObjectType::Item, "gem", "", area, Vec3::ZERO);
        w.holdings_mut(p).unwrap().inventory.push(item);
        w.take_due_for_test();
        for _ in 0..2 {
            frame(&mut w, 16.0);
        }
        assert_eq!(w.holdings(p).unwrap().inventory, [item]);
        assert!(w.get(item).is_some(), "the item is still there");
        let sent: Vec<_> = w
            .take_due_for_test()
            .into_iter()
            .filter(|(to, e)| *to == p || *to == item || e.target == p || e.target == item)
            .collect();
        assert!(sent.is_empty(), "nothing is sent: {sent:?}");
    }

    /// An active item in the hero's area, at the AI level a script gave it (`SetAILevel`, `ForScript_SetAILevel` 0x0064B480);
    /// `None` leaves it at the -1 it is made with.
    fn item(w: &mut World, level: Option<i32>) -> u32 {
        let area = w.place(w.hero()).unwrap().area;
        let i = w.add(ObjectType::Item, "gem", "", area, Vec3::ZERO);
        w.activity_mut(i).unwrap().active = true;
        if let Some(level) = level {
            crate::ai::ai_level::set_ai_level(w, i, level);
        }
        i
    }

    /// An item a script gave a level stays in that level's list from frame to frame and is taken by the pass, its own
    /// update run (`CCItem::Update` 0x00752B40, slot 87); an item with no level (-1) is in no list.
    #[test]
    fn update_0x00752b40_an_item_a_script_levelled_stays_listed_and_one_without_is_in_none() {
        let mut w = World::default();
        w.slice.set_clock(|| 0);
        let levelled = item(&mut w, Some(2));
        let plain = item(&mut w, None);
        for ms in [16.0, 40.0] {
            frame(&mut w, ms);
            assert!(w.slice.list(2).contains(&levelled), "still level 2's");
            assert!((0..5).all(|l| !w.slice.list(l).contains(&plain)), "-1 is in no list");
        }
        assert_eq!(w.update_ms(levelled, 0.0), 40.0, "its update read its timer");
    }

    /// `CCItem::Update` (0x00752B40) updates its effects holder (+0x70 slot +0x10, `UpdateEffects` 0x007A1800, CALL at
    /// 0x00752B62): a levelled item's timed effect ends at its first turn after its time is up; an unlevelled item's stays.
    #[test]
    fn update_0x00752b40_a_levelled_items_timed_effect_ends_at_its_turn() {
        let mut w = World::default();
        w.slice.set_clock(|| 0);
        let levelled = item(&mut w, Some(0));
        let plain = item(&mut w, None);
        let ends = w.clock().now + 10.0;
        for i in [levelled, plain] {
            w.effects_mut(i).unwrap().push(crate::game::effects::EffectData {
                id: 1,
                kind: SCRIPTED_EFFECT,
                duration_type: crate::game::effects::DURATION_TEMPORARY,
                duration_ms: 10000,
                ..Default::default()
            });
        }
        frame(&mut w, 16.0);
        assert_eq!(w.effects(levelled).unwrap().len(), 1, "its time is not up");
        w.clock_mut().now = ends + 1.0;
        frame(&mut w, 16.0);
        assert!(w.effects(levelled).unwrap().is_empty(), "ended at its turn");
        assert_eq!(w.effects(plain).unwrap().len(), 1, "never updated");
    }

    /// An item with a command a past step finished, at the given level.
    fn finished_item(w: &mut World, level: Option<i32>) -> u32 {
        let i = item(w, level);
        w.add_command(
            i,
            crate::game::commands::CommandData {
                kind: crate::game::commands::WAIT,
                ..Default::default()
            },
        );
        w.start_next(i, &crate::game::NoTables);
        w.complete(i, crate::game::commands::SUCCESSFUL);
        w.step += 1;
        i
    }

    /// `CCItem::Update` (0x00752B40) steps its commands (`StepCommands` 0x0073D320, CALL at 0x00752B68): a levelled item's
    /// command finished at an earlier step ends at its turn; an unlevelled item's stays current.
    #[test]
    fn update_0x00752b40_a_levelled_item_ends_its_finished_command_at_its_turn() {
        let mut w = World::default();
        let levelled = finished_item(&mut w, Some(1));
        let plain = finished_item(&mut w, None);
        frame(&mut w, 16.0);
        assert!(
            w.orders(levelled).unwrap().current.is_none(),
            "its finished command ended"
        );
        assert!(w.finished(plain), "not updated: still current, still finished");
    }

    /// An item no script gave a level is made in no list (`CCItem::CCItem` 0x00756A40 calls no `SetAILevel`; it holds -1), so
    /// `CCItem::Update` (0x00752B40) never runs for it: frame after frame it is given no time, an effect whose time is up
    /// stays and a command a past step finished stays current.
    #[test]
    fn update_0x00752b40_an_item_no_script_levelled_is_never_updated() {
        let mut w = World::default();
        w.slice.set_clock(|| 0);
        let plain = finished_item(&mut w, None);
        w.effects_mut(plain).unwrap().push(crate::game::effects::EffectData {
            id: 1,
            kind: SCRIPTED_EFFECT,
            duration_type: crate::game::effects::DURATION_TEMPORARY,
            ..Default::default()
        });
        for ms in [16.0, 40.0, 16.0] {
            w.clock_mut().now += 1.0;
            frame(&mut w, ms);
        }
        assert_eq!(w.effects(plain).unwrap().len(), 1, "its effects holder is not updated");
        assert!(w.finished(plain), "its commands are not stepped");
        assert!(
            (0..5).all(|l| !w.slice.list(l).contains(&plain)),
            "it is in no level's list"
        );
        assert_eq!(
            w.update_ms(plain, 16.0),
            0.0,
            "its update is given no time: its timer was never read"
        );
    }

    /// `CCItem::Update` (0x00752B40) updates the effects holder (0x00752B62) before it steps the commands (0x00752B68): the
    /// REMOVE_EFFECT of an effect whose time is up runs while the command a past step finished is still the current one.
    #[test]
    fn update_0x00752b40_the_effects_end_before_the_finished_command_does() {
        use crate::scripting::commands::names::{GET_COMMAND_TYPE, GET_CURRENT_COMMAND, INT_TO_STRING, PRINT_STRING};
        use crate::scripting::machine::{Op, Script};
        use crate::scripting::value::Value;
        use std::sync::Arc;
        /// The item's script: PrintString(IntToString(GetCommandType(GetCurrentCommand(OBJECT_SELF))), 0).
        struct Handler(Arc<Script>);
        impl crate::scripting::events::Scripts for Handler {
            fn load(&mut self, name: &str) -> Option<Arc<Script>> {
                (name == "gem_events").then(|| self.0.clone())
            }
        }
        let action = |command, args| Op::Action { command, args };
        let mut scripts = Handler(Arc::new(Script::assemble(
            "gem_events",
            vec![
                Op::Const(Value::Int(0)),
                Op::SelfObject,
                action(GET_CURRENT_COMMAND, 1),
                action(GET_COMMAND_TYPE, 1),
                action(INT_TO_STRING, 1),
                action(PRINT_STRING, 2),
                Op::Retn,
            ],
        )));
        let mut w = World::default();
        w.slice.set_clock(|| 0);
        let i = finished_item(&mut w, Some(0));
        w.script_state_mut(i).unwrap().script = "gem_events".into();
        w.effects_mut(i).unwrap().push(crate::game::effects::EffectData {
            id: 1,
            kind: SCRIPTED_EFFECT,
            duration_type: crate::game::effects::DURATION_TEMPORARY,
            ..Default::default()
        });
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.scripts = Some(&mut scripts);
        update_creatures(&mut f, 16.0, false, &OpenHost, &mut |_, _| {});
        assert_eq!(
            f.game.printed().first(),
            Some(&crate::game::commands::WAIT.to_string()),
            "the REMOVE_EFFECT ran with the command still current: {:?}",
            f.game.printed()
        );
        assert!(w.effects(i).unwrap().is_empty(), "the effect ended");
        assert!(w.orders(i).unwrap().current.is_none(), "then the command did");
    }

    /// A trigger with a command a past step finished, its active byte as given.
    fn finished_trigger(w: &mut World, active: bool) -> u32 {
        let area = w.place(w.hero()).unwrap().area;
        let t = w.add(ObjectType::Trigger, "trap", "", area, Vec3::ZERO);
        w.activity_mut(t).unwrap().active = true;
        w.add_command(
            t,
            crate::game::commands::CommandData {
                kind: crate::game::commands::WAIT,
                ..Default::default()
            },
        );
        w.start_next(t, &crate::game::NoTables);
        w.complete(t, crate::game::commands::SUCCESSFUL);
        w.activity_mut(t).unwrap().active = active;
        w.step += 1;
        t
    }

    /// `CCTrigger::Update` (0x00798DB0) steps its commands (`StepCommands` at 0x00798DCD): at its turn in level 0 an
    /// active trigger's command finished at an earlier step ends.
    #[test]
    fn update_0x00798db0_a_trigger_ends_its_finished_command_at_its_turn() {
        let mut w = World::default();
        let t = finished_trigger(&mut w, true);
        let mut f = crate::scripting::delivery::functions(&mut w);
        update_creatures(&mut f, 16.0, false, &OpenHost, &mut |_, _| {});
        assert!(w.slice.list(0).contains(&t), "the trigger is level 0's");
        assert!(w.orders(t).unwrap().current.is_none(), "its finished command ended");
    }

    /// An inactive trigger's finished command stays current: `World_Update` (0x0064B010) passes it by and `StepCommands`
    /// (0x0073D320) tests the active byte +0x2C5 at its head.
    #[test]
    fn update_0x00798db0_an_inactive_trigger_keeps_its_finished_command() {
        let mut w = World::default();
        let t = finished_trigger(&mut w, false);
        let mut f = crate::scripting::delivery::functions(&mut w);
        update_creatures(&mut f, 16.0, false, &OpenHost, &mut |_, _| {});
        assert!(w.finished(t), "still current, still finished");
    }

    /// `CCTrigger::Update` (0x00798DB0) calls only `ObjectTimer::Update` and `StepCommands`: no effects holder (a placeable's
    /// slot +0x10, 0x0074DA72), so a trigger's effects do not age at its turn while a placeable's do.
    #[test]
    fn update_0x00798db0_a_trigger_ages_no_effects() {
        let mut w = World::default();
        let area = w.place(w.hero()).unwrap().area;
        let with_instant = |w: &mut World, kind: ObjectType| {
            let id = w.add(kind, "o", "", area, Vec3::ZERO);
            w.activity_mut(id).unwrap().active = true;
            w.effects_mut(id).unwrap().push(crate::game::effects::EffectData {
                duration_type: crate::game::effects::DURATION_INSTANT,
                ..Default::default()
            });
            id
        };
        let trigger = with_instant(&mut w, ObjectType::Trigger);
        let placeable = with_instant(&mut w, ObjectType::Placeable);
        for _ in 0..2 {
            let mut f = crate::scripting::delivery::functions(&mut w);
            update_creatures(&mut f, 16.0, false, &OpenHost, &mut |_, _| {});
        }
        assert!(w.effects(placeable).unwrap().is_empty(), "the placeable's aged");
        assert_eq!(w.effects(trigger).unwrap().len(), 1, "the trigger's did not");
    }

    /// A turn that changes another creature's level moves it at once (`AIMaster::SetAILevel` 0x0064B400: `LevelList::Remove`
    /// 0x0064B210 from its list, `AddUnique` 0x0064B2B0 to the end of the new one), so the pass under way meets it in its new
    /// level, once: B, moved by A's step from level 1 to level 2, runs in level 2's turn and not in level 1's. The cursor is
    /// not moved by the list's change (+0x10 is left as it was), so level 2's walk, stepping it on first, starts at B.
    #[test]
    fn a_level_changed_in_a_turn_moves_the_creature_in_the_pass_under_way() {
        let mut w = World::default();
        let a = creature(&mut w, "a", 4);
        let c = creature(&mut w, "c", 2);
        let b = creature(&mut w, "b", 1);
        let mut stepped = Vec::new();
        let mut f = crate::scripting::delivery::functions(&mut w);
        update_creatures(&mut f, 16.0, false, &OpenHost, &mut |f, id| {
            if id == f.game.world.hero() {
                return;
            }
            stepped.push(id);
            if id == a {
                crate::ai::ai_level::store_ai_level(f.game.world, b, 2);
            }
        });
        assert_eq!(stepped, [a, b, c]);
        assert_eq!(w.slice.list(2), &[c, b]);
        assert!(w.slice.list(1).is_empty());
    }

    /// An area of effect ages its effects at its turn, after its duration's countdown (`CCAreaOfEffectObject::Update` 0x007E4AF0:
    /// the effects holder at 0x007E4C43); one whose duration is used up destroys itself and returns before (0x007E4C18), its
    /// effects left as they were.
    #[test]
    fn an_area_of_effect_ages_its_effects_unless_its_duration_ran_out() {
        let aoe = |w: &mut World, duration_ms: u32| {
            let area = w.place(w.hero()).unwrap().area;
            let id = w.add(ObjectType::AreaOfEffect, "aoe", "", area, Vec3::ZERO);
            w.activity_mut(id).unwrap().active = true;
            let o = w.get_mut(id).unwrap();
            o.aoe = Some(crate::game::combat::aoe::AoeData {
                row: 0,
                shape: 0,
                radius: 1.0,
                width: 0.0,
                length: 0.0,
                creator: crate::scripting::value::OBJECT_INVALID,
                duration_ms,
                duration_type: crate::game::effects::DURATION_TEMPORARY,
                ability: 0,
                flags: 0,
                stationary: true,
                linked: false,
                corners: [Vec2::ZERO; 4],
                owner: crate::scripting::value::OBJECT_INVALID,
                effect: 0,
                heartbeat_pending: false,
            });
            // An instant effect: its holder's next age drops it (`EffectsManager::Update` 0x007A1500).
            w.effects_mut(id).unwrap().push(crate::game::effects::EffectData {
                duration_type: crate::game::effects::DURATION_INSTANT,
                ..Default::default()
            });
            id
        };
        let mut w = World::default();
        let lasting = aoe(&mut w, 60_000);
        let spent = aoe(&mut w, 0);
        // Two frames: the first update of each only sets its ObjectTimer.
        for _ in 0..2 {
            let mut f = crate::scripting::delivery::functions(&mut w);
            update_creatures(&mut f, 16.0, false, &OpenHost, &mut |_, _| {});
        }
        assert!(w.effects(lasting).unwrap().is_empty(), "aged at its turn");
        assert!(
            !w.effects(spent).unwrap().is_empty(),
            "the one that destroyed itself returned before its effects were aged"
        );
        // Its destroy comes due in the next drain with its owner gone (neither an area nor an object), so the handler goes
        // on to `CCObject::EventHandler` and the area of effect is destroyed (0x007E4AAA).
        assert!(w.next_due().is_none());
        assert!(w.get(spent).is_none(), "destroyed by the drain");
    }

    /// `CCAreaOfEffectObject::Update` (0x007E4AF0) runs `StepCommands` (0x0073D320, at 0x007E4C52) only when it goes on: an
    /// area of effect whose duration lasts ends its finished command with success at its turn; one whose duration is used up
    /// destroys itself and returns at 0x007E4C3A, before the step, its finished command still current.
    #[test]
    fn update_0x007e4af0_steps_the_commands_only_of_an_area_of_effect_that_goes_on() {
        let aoe = |w: &mut World, duration_ms: u32| {
            let area = w.place(w.hero()).unwrap().area;
            let id = w.add(ObjectType::AreaOfEffect, "aoe", "", area, Vec3::ZERO);
            w.activity_mut(id).unwrap().active = true;
            let o = w.get_mut(id).unwrap();
            o.aoe = Some(crate::game::combat::aoe::AoeData {
                duration_ms,
                duration_type: crate::game::effects::DURATION_TEMPORARY,
                heartbeat_pending: false,
                ..Default::default()
            });
            w.add_command(
                id,
                crate::game::commands::CommandData {
                    kind: crate::game::commands::WAIT,
                    floats: vec![1.0],
                    ..Default::default()
                },
            );
            assert!(w.start_next(id, &crate::game::NoTables).is_some());
            w.complete(id, crate::game::commands::SUCCESSFUL);
            id
        };
        let mut w = World::default();
        let lasting = aoe(&mut w, 60_000);
        let spent = aoe(&mut w, 0);
        w.step += 1;
        let mut f = crate::scripting::delivery::functions(&mut w);
        update_creatures(&mut f, 16.0, false, &OpenHost, &mut |_, _| {});
        assert!(
            w.orders(lasting).unwrap().current.is_none(),
            "its finished command ended"
        );
        assert!(w.finished(spent), "destroying itself, its step not run");
        assert!(w.activity(spent).unwrap().destroy_pending);
    }

    /// The order is the slice's lists, never a hash map's: the same world updates its creatures in the same order every run.
    /// The slice's clock stands still, so no level's budget (Clock::Microseconds 0x004BFFF0) ends a pass early on a loaded
    /// machine: only the order is pinned here; the budget's cut has its own tests over a fake clock.
    #[test]
    fn the_order_is_the_same_every_run() {
        let run = || {
            let mut w = World::default();
            w.slice.set_clock(|| 0);
            for (i, level) in [1, 4, 2, 1, 3, 0, 2].into_iter().enumerate() {
                creature(&mut w, &format!("c{i}"), level);
            }
            let mut order = Vec::new();
            let mut f = crate::scripting::delivery::functions(&mut w);
            update_creatures(&mut f, 16.0, false, &OpenHost, &mut |_, id| order.push(id));
            order
        };
        let first = run();
        assert!((0..8).all(|_| run() == first), "{first:?}");
    }

    /// `CCCreature::Update` (0x006BE4B0) decides once, at its head, what of it runs: nothing where it returns there (0x006BE4D9,
    /// the active byte); the Combatant block (0x006BE77F) holds perception and, inside it, the statue block (0x006BE7A9) the
    /// party's update for the controlled creature (0x006BE876) and the twitch's second call where the ambient flag is clear
    /// (0x006BE87B); the ambient flag (0x006BE5F4) gives the twitch's first call (0x006BE6D2) instead.
    #[test]
    fn turn_of_0x006be4b0_decides_each_block_once_at_the_head() {
        let mut w = World::default();
        let c = creature(&mut w, "c", 1);
        let turn = turn_of(&w, c).expect("an active creature in a level list is updated");
        assert!(turn.combatant_block && turn.statue_block && !turn.ambient && !turn.controlled);
        assert!(turn.twitch_in_statue_block() && !turn.twitch_in_ambient() && !turn.party_update());
        // A statue: perception still, nothing of the statue block, so no twitch's second call.
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .statue
            .is_statue = true;
        let turn = turn_of(&w, c).unwrap();
        assert!(turn.combatant_block && !turn.statue_block && !turn.twitch_in_statue_block());
        // A non-combatant: neither block.
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .statue
            .is_statue = false;
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .profile
            .combatant = 1;
        let turn = turn_of(&w, c).unwrap();
        assert!(!turn.combatant_block && !turn.statue_block);
        // The ambient flag: the twitch's first call, never its second.
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .profile
            .combatant = 0;
        w.script_state_mut(c)
            .unwrap()
            .locals
            .ints
            .insert("AMBIENT_SYSTEM_STATE".into(), 1);
        let turn = turn_of(&w, c).unwrap();
        assert!(turn.twitch_in_ambient() && !turn.twitch_in_statue_block());
        // The controlled creature's statue block runs the party's update.
        let hero = w.hero();
        w.activity_mut(hero).unwrap().active = true;
        /// Fixture: the controlled creature's AI level (`CSERVERAIMASTER_AI_LEVEL_VERY_HIGH`).
        const CONTROLLED_LEVEL: i32 = 4;
        crate::ai::ai_level::store_ai_level(&mut w, hero, CONTROLLED_LEVEL);
        assert!(turn_of(&w, hero).is_some_and(|t| t.controlled && t.party_update()));
        // Inactive: the update returns at its head, and nothing of it runs.
        w.activity_mut(c).unwrap().active = false;
        assert_eq!(turn_of(&w, c), None);
    }

    /// `CCCreature::Update` (0x006BE4B0) returns at its head for a conversation's participant (0x006BE51C), before its
    /// `ObjectTimer` is read (0x006BE58D): none of its update runs, its step included, while it is one, and its first update
    /// after is given all the time since its last (0x006BE59A, `[ObjectTimer+8]`), which its heartbeat counts (0x006BE89C).
    #[test]
    fn update_0x006be4b0_a_participant_runs_nothing_and_is_given_all_its_time_after() {
        let mut w = World::default();
        w.slice.set_clock(|| 0);
        let c = creature(&mut w, "c", 1);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap()).heartbeat = Some(1000.0);
        let frame = |w: &mut World, ms: f32| {
            let mut stepped = false;
            let mut f = crate::scripting::delivery::functions(w);
            update_creatures(&mut f, ms, false, &OpenHost, &mut |_, id| stepped |= id == c);
            stepped
        };
        // The first update only sets the timer.
        assert!(frame(&mut w, 100.0));
        w.frozen.insert(c);
        for _ in 0..3 {
            assert!(!frame(&mut w, 100.0), "a participant's step does not run");
            assert_eq!(
                crate::test_support::creature_data(w.get(c).unwrap()).timers.heartbeat_s,
                0.0
            );
        }
        w.frozen.remove(&c);
        assert!(frame(&mut w, 100.0));
        let counted = crate::test_support::creature_data(w.get(c).unwrap()).timers.heartbeat_s;
        assert!((counted - 0.4).abs() < 1e-4, "{counted}");
    }

    /// The heartbeat (0x006BE889) is outside the Combatant (0x006BE786) and statue (0x006BE7A9) blocks: a statue and a
    /// non-combatant count it too. With the interval (+0xC98) above 0, the update's seconds are added to +0xC9C and, strictly
    /// past the interval (0x006BE8BA), HEARTBEAT2 (0x51, 0x006BE904) is queued with float 0 the sum (0x006BE90B), the creature
    /// its creator and target, and the sum reset to 0 (0x006BE946).
    #[test]
    fn update_0x006be4b0_a_statue_and_a_non_combatant_beat_with_the_sum_as_float_0() {
        let mut w = World::default();
        w.slice.set_clock(|| 0);
        let statue = creature(&mut w, "s", 1);
        let idle = creature(&mut w, "n", 1);
        crate::test_support::creature_data_mut(w.get_mut(statue).unwrap())
            .statue
            .is_statue = true;
        crate::test_support::creature_data_mut(w.get_mut(idle).unwrap())
            .profile
            .combatant = 1;
        for c in [statue, idle] {
            crate::test_support::creature_data_mut(w.get_mut(c).unwrap()).heartbeat = Some(0.05);
        }
        for ms in [16.0, 100.0] {
            let mut f = crate::scripting::delivery::functions(&mut w);
            update_creatures(&mut f, ms, false, &OpenHost, &mut |_, _| {});
        }
        let beats: Vec<_> = w
            .take_due_events_for_test()
            .into_iter()
            .filter(|e| e.kind == crate::game::creature_update::HEARTBEAT2)
            .collect();
        for c in [statue, idle] {
            let e = beats.iter().find(|e| e.creator == c).expect("beat");
            assert_eq!(
                e.target,
                crate::scripting::value::OBJECT_INVALID,
                "no target field (0x006BE901..0x006BE918)"
            );
            assert_eq!(e.data.floats(), [crate::ai::ai_slice::secs_of_ms(100.0)]);
            assert_eq!(
                crate::test_support::creature_data(w.get(c).unwrap()).timers.heartbeat_s,
                0.0
            );
        }
    }

    /// At exactly the interval the heartbeat does not beat (0x006BE8C1 `JP` past it when the interval is not below the sum),
    /// and an interval of 0 counts nothing (0x006BE896).
    #[test]
    fn update_0x006be4b0_the_heartbeat_beats_only_strictly_past_a_positive_interval() {
        let mut w = World::default();
        w.slice.set_clock(|| 0);
        let at = creature(&mut w, "a", 1);
        let off = creature(&mut w, "o", 1);
        crate::test_support::creature_data_mut(w.get_mut(at).unwrap()).heartbeat =
            Some(crate::ai::ai_slice::secs_of_ms(250.0));
        crate::test_support::creature_data_mut(w.get_mut(off).unwrap()).heartbeat = Some(0.0);
        for ms in [16.0, 250.0] {
            let mut f = crate::scripting::delivery::functions(&mut w);
            update_creatures(&mut f, ms, false, &OpenHost, &mut |_, _| {});
        }
        assert!(
            !w.take_due_events_for_test()
                .iter()
                .any(|e| e.kind == crate::game::creature_update::HEARTBEAT2)
        );
        assert_eq!(
            crate::test_support::creature_data(w.get(off).unwrap())
                .timers
                .heartbeat_s,
            0.0
        );
    }

    /// The commands' step (`StepCommands`, 0x006BE958) is the update's last call, after the heartbeat (0x006BE889): at the
    /// step the heartbeat has counted this update's seconds.
    #[test]
    fn update_0x006be4b0_the_step_runs_after_the_heartbeat() {
        let mut w = World::default();
        w.slice.set_clock(|| 0);
        let c = creature(&mut w, "c", 1);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap()).heartbeat = Some(1000.0);
        let mut seen = Vec::new();
        for ms in [16.0, 100.0] {
            let mut f = crate::scripting::delivery::functions(&mut w);
            update_creatures(&mut f, ms, false, &OpenHost, &mut |f, id| {
                if id == c {
                    seen.push(
                        crate::test_support::creature_data(f.game.world.get(c).unwrap())
                            .timers
                            .heartbeat_s,
                    );
                }
            });
        }
        assert_eq!(seen, [0.0, crate::ai::ai_slice::secs_of_ms(100.0)]);
    }

    /// With no turn nothing of the update runs, its step included: an inactive creature's step is never called
    /// (0x006BE4D9 jumps past `StepCommands`, 0x006BE958).
    #[test]
    fn a_creature_whose_update_returns_at_its_head_does_not_step() {
        let mut w = World::default();
        w.slice.set_clock(|| 0);
        let a = creature(&mut w, "a", 1);
        let b = creature(&mut w, "b", 1);
        w.activity_mut(b).unwrap().active = false;
        /// Fixture: one frame's milliseconds.
        const FRAME_MS: f32 = 16.0;
        let mut stepped = Vec::new();
        let mut f = crate::scripting::delivery::functions(&mut w);
        update_creatures(&mut f, FRAME_MS, false, &OpenHost, &mut |_, id| stepped.push(id));
        assert!(stepped.contains(&a) && !stepped.contains(&b), "{stepped:?}");
    }
}
