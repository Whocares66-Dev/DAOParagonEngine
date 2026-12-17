//! The stages of one creature's update, including updates called out of turn.

use super::objects::end_finished_command;
use super::{CreatureHost, Frame, HostPart};
use crate::game::Game;
use crate::game::combat::perception::PerceptionFrame;
use crate::scripting::events::Dispatched;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A creature's turn: whose it is, and which parts of `CCCreature::Update` (0x006BE4B0) run for it, decided once at the
/// update's head ([`turn_of`]). This is the one place that decides: the core's parts and the host's per-creature
/// systems run as it says and test none of its conditions again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    pub id: u32,
    /// The update's ambient flag (`[ESP+0x17]`, set at 0x006BE5F4): not in the party (0x006BE55F) and
    /// AMBIENT_SYSTEM_STATE's ENABLED bit (0x006BE5EC). The ambient branch runs, and the twitch's first call
    /// (0x006BE6D2).
    pub ambient: bool,
    /// The `Combatant` (+0xBD4) = 0 block (0x006BE77F): perception (0x006BE786).
    pub combatant_block: bool,
    /// Inside it, the statue (+0xC94) = 0 block (0x006BE7A9): the party byte to the rings, the party's update, the
    /// twitch's second call.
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

/// The head of `CCCreature::Update` (0x006BE4B0): `None` where it returns at once and nothing of it runs (0x006BE4D9
/// the active byte +0x2C5, 0x006BE4F0 no mode controller, 0x006BE51C a participant of the conversation playing, and a
/// creature the pass did not take: [`crate::game::creature_update::updates`]); else its [`Turn`], the blocks decided in
/// the function's order.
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
        controlled: crate::game::party::selection::controlled(world.party_state()) == id,
    }
}

/// The app supplies the level and the same creature schedules it uses in the world pass.
/// A headless world has neither.
#[derive(bevy_ecs::resource::Resource)]
pub struct DirectUpdateHost(pub fn(&World) -> Box<dyn CreatureHost>);

/// The direct slot 0x15C call in Conversation::SendAmbientContinue (0x007F27B3). The handler has
/// returned, but ReleaseLookAt has not yet reapplied the pose or reset the timer. Only the active
/// and participant gates apply here, independently of the AI level and world pass.
pub fn update_out_of_turn(game: &mut Game<'_>, id: u32) {
    let world = &mut *game.world;
    if !world.get(id).is_some_and(|o| o.kind == ObjectType::Creature)
        || !world.activity(id).is_some_and(|a| a.active)
        || (world.game_mode_controller().mode() == crate::gui::GameMode::Dialog && world.is_participant(id))
    {
        return;
    }
    let ms = world.update_object_timer(id);
    let previous = world.slice_mut().direct.replace((id, ms));
    let installed = world
        .ecs()
        .get_resource::<DirectUpdateHost>()
        .map(|make| (make.0)(world));
    let host = installed.as_deref().unwrap_or(&super::OpenHost);
    let frame = Frame {
        frame_ms: ms,
        perception: crate::game::combat::perception::perception_frame(world, ms),
    };
    let mut run = UpdateRun::at_turn(id);
    let mut done = game.world.take_delivered_now();
    while let Some(part) = run.next(game, &frame, host, &mut done) {
        host.run_part(game.world, part);
    }
    game.world.slice_mut().direct = previous;
    done.absorb(game.world.take_delivered_now());
    game.world.script_delivery_mut().delivered = done;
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
    /// Its step has run: the effect it shows, as its ExecuteEffect sub-action takes it up (`show_top_effect`).
    EffectPose,
    /// Its step has run, or its head returned.
    Over,
}

/// One creature's update (`CCCreature::Update` 0x006BE4B0) as it runs: the core's parts in the exe's order, stopping at
/// each part the host runs ([`HostPart`]). The update's order is written here and nowhere else: the host calls
/// [`UpdateRun::next`] and runs the part it answers until it answers none.
#[derive(Clone, Copy, Debug)]
pub struct UpdateRun {
    id: u32,
    turn: Option<Turn>,
    stage: Stage,
}

impl UpdateRun {
    /// A creature's update at its turn of the pass ([`crate::ai::ai_slice::next_creature`]).
    pub fn at_turn(id: u32) -> Self {
        Self {
            id,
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

    /// `CCCreature::Update` (0x006BE4B0) for ordinary and out-of-turn updates. Run up to the next host part,
    /// or hand the creature back to the pass when done. What the scripts the parts ran did is logged in `done`.
    pub fn next(
        &mut self,
        f: &mut Game<'_>,
        frame: &Frame,
        host: &dyn CreatureHost,
        done: &mut Dispatched,
    ) -> Option<HostPart> {
        loop {
            match (self.stage, self.turn) {
                (Stage::Head, _) => {
                    self.turn = turn_of(f.world, self.id);
                    if self.turn.is_some_and(|turn| turn.ambient)
                        && let Some(scripts) = f.scripts.as_deref_mut()
                    {
                        crate::game::creature_update::ambient(
                            f.world,
                            scripts,
                            f.tables,
                            self.id,
                            frame.frame_ms,
                            done,
                        );
                    }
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
                    statue_block(f, frame.frame_ms, frame.perception.as_ref(), turn, host);
                    self.stage = Stage::StatueEnd;
                    if turn.party_update() {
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
                    self.stage = Stage::EffectPose;
                    return Some(HostPart::Step(turn));
                }
                (Stage::EffectPose, _) => {
                    crate::game::effects::animation::show_top_effect(f, self.id);
                    self.stage = Stage::Over;
                }
                (Stage::Effects | Stage::StatueEnd | Stage::Heartbeat, None) | (Stage::Over, _) => {
                    self.stage = Stage::Over;
                    return None;
                }
            }
        }
    }
}

/// The update of one creature from its effects through the statue block's melee rings (V8c to V8f), at its turn: each
/// block run as its [`Turn`] says, the parts testing none of its conditions.
fn statue_block(f: &mut Game<'_>, ms: f32, perception: Option<&PerceptionFrame>, turn: Turn, host: &dyn CreatureHost) {
    let id = turn.id;
    let seconds = crate::ai::ai_slice::secs_of_ms(ms);
    // V8c: the effects (0x007A1800, from 0x006BE6F2) and the pending effect (0x006BE6FF-0x006BE76F).
    crate::game::effects::age::age_effects(f, id);
    if f.tables.has_install() {
        let playing = f.world.playing(id);
        crate::game::effects::animation::pending_effect(f.world, id, f.tables, playing);
    }
    // V8d: a hidden corpse (0x006BE771).
    crate::game::combat::decay::decay_corpse_hidden(f, id, seconds);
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
        crate::game::combat::perception::perceive_one(f.world, perception, id, f.tables, senses);
    }
    if !turn.statue_block {
        return;
    }
    // V8f: the statue block (0x006BE7A9): the party byte (0x006BE7E8), the threat table (0x006BE7EE), the roam check
    // (0x006BE7FA), ClearTargetIfGone (0x006BE805), regeneration (0x006BE829), the rings (0x006BE853).
    crate::game::creature_update::refresh_party_byte(f.world, id);
    crate::game::combat::threat::threat_update(f, id, ms);
    // 0x006BE7F5 uses this creature's ObjectTimer. Idle creatures need no time lookup or ECS change.
    if f.world.creature(id).is_some_and(|c| c.timers.approach.ticking) {
        let update_ms = f.world.update_ms(id, ms);
        if let Some(creature) = f.world.creature_mut(id) {
            creature.timers.approach.tick_approach_timer(update_ms);
        }
    }
    crate::game::creature_update::check_roam_distance(f.world, id, ms);
    crate::game::combat::combat_data::clear_creatures_target_if_gone(f.world, id);
    crate::world::properties::regeneration::regenerate_one(f, id, seconds);
    crate::game::combat::melee_ring::refresh_melee_ring(
        f.world,
        f.tables,
        id,
        crate::game::combat::melee_ring::Walls::WalkGrid,
    );
}

/// The end of one creature's update after the host's part of the statue block (the party's update, then the twitch
/// where the ambient flag is clear, 0x006BE884): the heartbeat (V8g, 0x006BE889), then the head of its commands' step
/// (V8h, `CCObject::StepCommands` 0x0073D320 at 0x006BE958): a command whose sub-actions a past step finished ends in
/// success, its COMMAND_COMPLETE run at once ([`crate::scripting::events::end_finished_command`]), so the objects after
/// it see what its handler did. The host's command step follows.
fn after_statue_block(f: &mut Game<'_>, frame: &Frame, id: u32, done: &mut Dispatched) {
    crate::game::creature_update::heartbeat(f.world, id, frame.frame_ms);
    end_finished_command(f, id, done);
    crate::ai::tactics::controlled::poke_if_idle(f, id, done);
}
