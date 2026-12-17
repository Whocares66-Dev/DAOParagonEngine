//! The game's frame (`CClientExoApp::FrameUpdate` 0x005D7560 into `GameModeController::Update` 0x00641F90), its order
//! declared once ([`FRAME`]) and walked by [`FrameRun`], and the creatures' updates inside it, each creature's whole
//! before the next's (`World_Update` 0x0064B010, issue #435).
//!
//! # The frame's order
//!
//! A frame, in the exe's order, each step with the requirement that states it:
//!
//! 1. The clock. The world clock is advanced to the host's reading (`EC::WorldTimer::Advance` 0x00A35A10, in
//!    FrameUpdate before the controller's update; [`World::advance_clock`]). [game_modes
//!    `the_frames_clock_advances_before_the_switch`; frame
//!    `the_host_parts_run_under_the_mode_the_switch_entered_and_the_frames_clock`]
//! 2. The switch. The controller makes its one switch (`SwitchMode` 0x00641D30, CALL at 0x00641F9A): the modes' Leave
//!    and Enter with the host's mode parts ([`World::update_game_mode`]). [game_modes
//!    `a_frame_switches_then_runs_the_passes_then_the_modes_update`; world
//!    `the_switch_comes_before_the_worlds_gate_is_asked`] What the Leave and the Enter asked of the host's bodies (the
//!    dialogue's entry acts, a release's clip, the party after a conversation, 0x006911B2) is the host's part
//!    [`HostPart::Switched`], right after it. [frame
//!    `a_conversation_left_by_the_switch_is_left_at_the_switchs_host_part`]
//! 3. The gate. Steps 4 to 10 belong to a mode that runs the world (its slot +0x48 at 0x00641FA8, and the app's
//!    ClientAIMaster at 0x00641FBC; with no mode, `JZ` 0x00641FA4, none of them). A step marked [`Gate::Mode`] is
//!    passed over in any other mode; one marked [`Gate::Own`] runs in every frame and asks its own gate, which holds
//!    what the exe's gate holds and lets through what other callers of the same code run (the drain's
//!    [`crate::scripting::events::frame_drains`]). Each step's own gate also holds it while the clocks are stopped
//!    (0x0064A30B, 0x0064B027). [world `the_frames_gates_hold_the_objects_updates`,
//!    `the_frames_gates_hold_the_client_masters_walk`; game_modes
//!    `the_frame_updates_objects_only_in_a_mode_that_runs_the_world`]
//! 4. The client pass (`ClientAIMaster::Update` 0x0064A2D0, CALL at 0x00641FC0): its timer (0x0064A2D9), then each
//!    shown object's client update in the list's order (`UpdateFade` at 0x0064A44C, slot +0x160 at 0x0064A463; a
//!    creature's is `CCCreature::AIUpdate` 0x006BD4D0):
//!    - (a) the host's part, [`HostPart::Client`]: the movement sounds' state (`UpdateMovementSoundState` 0x006AD8F0 at
//!      0x006BD53A), the clip events handed out (`DispatchAnimationEvents` 0x0069A600), the movement (slot 0x110,
//!      `UpdateMovement` 0x006BB890, with the root motion, the blocked tick and the position change's rustle), the body
//!      tilt (0x006A7AE0), the look-at, the fade [world
//!      `a_shown_object_gets_its_client_update_every_frame_outside_the_levels`]. The movement sounds are core's
//!      ([`crate::audio::movement_sound_state`]), each creature's run by the host in its turn after its movement;
//!    - (b) core's parts ([`client_parts`], #536): the shown corpses' decay (0x006BD58C), the melee rings' centres
//!      (0x006BD5F4), the cooldowns (`TickCooldowns` 0x0071CA70), the quickbar (0x006BD6B0, 0x006BD6BE) [scripting
//!      `the_frames_drain_comes_after_the_client_pass`];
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
//!     host's part of it (the camera, the steering, the dialogue's update, the loading mode's routine) and the roof
//!     fade (0x005CC4D0 at 0x00641FFA) follow the frame, the host's own. [game_modes
//!     `an_order_the_modes_update_gives_is_met_by_the_next_frames_object_pass`,
//!     `the_module_is_updated_only_where_the_mode_allows`; frame `the_modes_update_runs_after_the_objects_updates`]
//!
//! The order is data ([`FRAME`]): each step is core's function over the game or the name of a part only the host can
//! run ([`HostPart`]), marked with its gate. [`FrameRun::begin`] makes the head (the clock, the switch, the gate) and
//! [`FrameRun::next`] runs core's steps over the game up to the next host part, which it answers: the host runs that
//! part with its own data and calls `next` again, holding nothing of the game between. The creatures' updates (step 9)
//! are walked the same way: core's parts of each up to each host part.
//!
//! Gaps: step 2's host part is stated by no core requirement (the dialogue's entry acts and a release's clip are the
//! app's, `conversation/dialogue/starting.rs` and `conversation/cutscene/frame_update.rs`); the app's client part (step
//! 4a) runs only in a mode that runs the world, as the exe's (a cut's actors' look-at is the cut's own update,
//! `creature/lookat.rs`; their clip sounds its `DispatchMappedCreatureAnimationSounds` 0x007CE560; the party picker's
//! clones its stage's, `GameModePartyPicker::StageEntry::Update` 0x00765880); the steps of `ClientAIMaster::Update` that Paragon does not hold (its
//! own queue of client events, 0x0064A328 to 0x0064A40B; `FlushDeferredRemovals` 0x00649C80; `VfxManager::Update`
//! 0x0079E820; the animation events' clear, slot 0x40 at 0x0064A4A6) are no step: the client events are not ported, the
//! removals are made where they are asked, the effects are the host's drawing and the clip events not taken are dropped
//! by the hand-out itself ([`crate::animation::clip_events::hand_out_clip_events`]).
//!
//! # The creatures' updates
//!
//! `World_Update` drains the AI events (`AIMaster::Update` 0x0064AF00, the host's
//! [`crate::scripting::events::dispatch_budgeted`]), rebuilds perception's creature trees
//! (`CCArea::RebuildCreatureTree` 0x00686C10), then walks the AI levels 4 to 0 and, for each creature its time slice
//! reaches ([`crate::ai::ai_slice::next_creature`], the budget measured between creatures), runs that creature's
//! `CCCreature::Update` (0x006BE4B0) through to its commands' step before it takes the next. So what one creature's
//! update does (a COMMAND_COMPLETE run at once, a target killed, a ring refreshed, a creature moved by a step) is seen
//! by the updates after it in the same frame, as vanilla's are; what it queues (`AIMaster::AddEventDeltaTime`
//! 0x0064ACE0: one list, due-time order, FIFO among equals) waits for the next frame's drain, as the drain is behind
//! it.
//!
//! The update, in the exe's order (audit order-creature-frame.md, V8a to V8h):
//! - V8a its `ObjectTimer` read: [`crate::ai::ai_slice::next_creature`];
//! - V8b the ambient flag, the ambient clock and its AMBIENT_CONTINUE run at once, then the host's
//!   twitch where the flag is set;
//! - V8c the effects' ageing and the death ([`crate::game::effects::age::age_effects`]), the pending effect
//!   ([`crate::game::effects::animation::pending_effect`]);
//! - V8d a hidden corpse's decay ([`crate::game::combat::decay::decay_corpse_hidden`]);
//! - V8e perception, in the modes that perceive ([`crate::game::combat::perception::perceive_one`]);
//! - V8f the statue block: the party byte, the threat table, the roam check, `ClearTargetIfGone`, regeneration, the
//!   melee rings; then the host's part of it, the party's update for the controlled creature, and
//!   the twitch where the ambient flag is clear;
//! - V8g the heartbeat, and V8h the head of the commands' step, then the host's command step.
//!
//! One creature's update is an [`UpdateRun`]: its `next` runs the core's parts in this order up to each part only the
//! host can run ([`HostPart`]: the twitch, the statue block's host part, the commands' step), which need the host's own
//! data (walkers, clips, the animation player); [`CreatureHost`] gives what the core's parts ask of the host. The app's
//! world pass and [`update_creatures`] (a host with no parts of its own) drive the same run, so the order is written
//! once. The approach countdown (`TickApproachTimer` 0x006A2D10, between the threat table and the roam check, its one
//! caller 0x006BE7F5) is ticked in the host's part of the statue block (scripting/abilities.rs `tick_approach`), where
//! the countdown's state is kept.
//!
//! The idle twitch has its two places (0x006BE6D2 in the ambient branch, 0x006BE884 at the statue block's end), chosen
//! by the update's ambient flag ([`Turn`]): the host runs it after `AMBIENT_CONTINUE` where the flag is set, after its
//! part of the statue block where it is clear.
//!
//! The level lists hold the placeables, triggers and areas of effect too, at level 0 ([`crate::ai::ai_slice`]); their
//! turns run their own updates ([`object_update`]).

mod creature;
mod objects;
mod pass;
mod schedule;

use crate::game::combat::perception::PerceptionFrame;
use crate::world::World;

#[cfg(test)]
use crate::scripting::events::Dispatched;

pub use creature::{Owed, Turn, UpdateRun, take_owed, turn_of, update_out_of_turn};
pub use objects::{object_update, update_step};
pub use pass::{Pass, begin, update_creatures};
pub use schedule::{Declared, FRAME, FrameRun, Gate, Step, client_parts, drain, mode_update, walk_frame};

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
    /// The rooms a creature's room sees ([`crate::world::area::creature_tree::RoomsSeen`]), which the creature trees'
    /// branches keep at the rebuild (`KDCreatureBranch::GetNodeMasks` 0x0067E420) and a perceiver's query is made with
    /// (0x006B8674).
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

/// The parts of the frame that only the host can run (its bodies, their movement and animation, its level's rays, its
/// commands' bodies), at which [`FrameRun::next`] stops, in the frame's order: the three of the frame's own steps, then
/// a creature's update's, each with the creature's [`Turn`] ([`UpdateRun::next`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostPart {
    /// What the switch's Leave and Enter asked of the host's bodies (0x00641F9A): the dialogue's entry acts, a
    /// release's clip, the party after a conversation (`GameModeDialog::Leave` 0x006910D0 at 0x006911B2).
    Switched,
    /// The client pass's walk of the shown objects as the host holds them (`ClientAIMaster::Update` 0x0064A2D0, slot
    /// +0x160 at 0x0064A463): the clip events' hand-out, the movement and its blocked tick, the tilt, the look-at, the
    /// fade.
    Client,
    /// The projectiles' flight over the host's level (`CProjectileManager::Update` 0x00679D20, the client pass's last
    /// call).
    Projectiles,
    /// The idle twitch (`UpdateIdleTwitch` 0x006AB6E0): after the ambient branch where the update's ambient flag is set
    /// (0x006BE6D2), at the statue block's end where it is clear (0x006BE884).
    Twitch(Turn),
    /// The host's part of the statue block, after the melee rings: the approach timer (`TickApproachTimer` 0x006A2D10)
    /// and, for the controlled creature, the party's update (`CCParty::Update` 0x00630F60 at 0x006BE876).
    Statue(Turn),
    /// The commands' step past its head (`StepCommands` 0x0073D320 at 0x006BE958): the command carried out.
    Step(Turn),
}

#[cfg(test)]
mod contract_tests;
#[cfg(test)]
mod tests;
