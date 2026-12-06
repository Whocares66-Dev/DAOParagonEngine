//! The interact command (type 37) carried out: where the creature stands, and the phases of its sync animation (GOG
//! DAOrigins.exe 1.05; two readings reconciled by paragon-agent-2, GitHub #360 item 1).
//!
//! The script command (`InteractWithObject`, 0x0065C110) queues the command (`functions.rs`). Its start
//! (`Commands::InteractStart`, 0x00743690) queues sub-actions: a reposition (14 then 42, or 15 then 39) unless the script
//! asked to skip it, then sub-action 53 (0x007A6EA0), the sync animation. This module holds what is pure: the placement
//! maths (`GdaTables::ComputeSyncPlacement`, 0x005CA860), the reposition chosen, the clip columns (0x007A4BC0) and the
//! phase sequence of sub-action 53. The host walks, turns and plays the clips.
//!
//! Read in the exe: a placeable's +0x130 is its orientation vector, the Y axis of the rotation its area instance stores
//! (`CCPlaceable::LoadFromAreaInstance` 0x0074EFE0: field 5, a quaternion at +0x13C, then `Quaternion::GetYAxis` into
//! `SetOrientation` 0x00694CE0), so a pure yaw of theta about +Z gives (-sin theta, cos theta); and the yaw is counter-clockwise
//! about +Z (`Quaternion::FromYawPitchRoll` 0x004EE200 builds Rz(yaw) Rx(pitch) Ry(roll), `RotateVector` turns x, y by the usual
//! cos and sin). The spot's height is the partner's plus Distance times the rotated vector's z, the partner's for a horizontal one.
//! The host passes the partner's +0x130 as it holds it (`Place::orientation`).

use super::CommandData;
use crate::ai::movement;
use crate::game::combat::attack::reach;
use crate::game::combat::perception;
use crate::math::{Quat, Vec3};
use crate::world::World;
use crate::world::game::Data;

/// The command data's slots (`Commands::InteractStart`, `QueueInteractCommand` 0x006A3920): flag 1 skip reposition, flag 2
/// the initiator, flag 4 play the exit.
pub const FLAG_SKIP: usize = 1;
pub const FLAG_INITIATOR: usize = 2;
pub const FLAG_PLAY_EXIT: usize = 4;

/// A row of table 123 that places a creature (`GdaTables::GetSyncPlacement` 0x005CA7B0): its Percentage is above 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SyncPlacement {
    pub angle_atk: f32,
    pub angle_targ: f32,
    pub distance: f32,
}

/// The row of table 123 for an interaction id, or none if it has no row or its Percentage is not above 0.
pub fn sync_placement(data: &dyn Data, row: i32) -> Option<SyncPlacement> {
    use crate::tables::syncplaceableanimations as sync;
    // `0.0 < Percentage` or false (`FCOM`, `TEST AH,0x41` at 0x005CA7FC): a NaN is no row either.
    sync::percentage(data, row).filter(|&pct| pct > 0.0)?;
    // The exe leaves its locals as they were where these three are absent (0x005CA860 sets none): no row is placed.
    Some(SyncPlacement {
        angle_atk: sync::angle_atk(data, row)?,
        angle_targ: sync::angle_targ(data, row)?,
        distance: sync::distance(data, row)?,
    })
}

/// A vector turned about +Z by `degrees` (positive counter-clockwise: `Quaternion::RotateVector` 0x004CB6D0 of a yaw,
/// `FromYawPitchRoll` 0x004EE200 with pitch and roll 0, the degrees made radians inside it by the exe's own factor).
fn turned(v: Vec3, degrees: f32) -> Vec3 {
    Quat::from_yaw_pitch_roll(degrees, 0.0, 0.0).rotate(v)
}

/// The half turn the facing is taken from (`180.0 - AngleATK`: the double at 0x00AF7ED8, `FSUBR` at 0x005CA925).
pub const SYNC_FACING_TURN: f32 = 180.0;

/// `GdaTables::ComputeSyncPlacement` (0x005CA860): the spot, the partner's position plus Distance times its orientation
/// turned by -AngleTarg (0x005CA8B8..0x005CA913, all three axes: a tilted vector's z lifts or lowers the spot, a longer one
/// moves it farther), and the facing vector, that orientation turned by 180 - AngleATK. `direction` is the partner's +0x130
/// as it is, neither normalized nor flattened.
pub fn compute_sync_placement(row: &SyncPlacement, position: Vec3, direction: Vec3) -> (Vec3, Vec3) {
    let to = turned(direction, -row.angle_targ);
    (
        position + to * row.distance,
        turned(direction, SYNC_FACING_TURN - row.angle_atk),
    )
}

/// What the start queues before the sync animation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reposition {
    /// Nothing: the script asked to skip it, or the creature is within its personal space of the spot.
    Nothing,
    /// Sub-action 14, a move to the spot within 0.1 m, then 42, a turn to the facing vector.
    Spot { spot: Vec3, facing: Vec3 },
    /// Sub-action 15, an approach within 0.1 m with no line of sight needed, then 39, a turn to the partner.
    Approach,
}

/// How near the approach and the move to the spot bring the creature (their float 0).
pub const REPOSITION_RANGE: f32 = 0.1;

/// The start's choice (0x00743690). `row` is the table-123 row where the partner is a placeable that has a usable one;
/// `partner` its position and orientation (+0x130); `creature` the creature's position and `per_space` its PersonalSpace (slot 0x9C).
pub fn reposition(skip: bool, row: Option<(SyncPlacement, Vec3, Vec3)>, creature: Vec3, per_space: f32) -> Reposition {
    if skip {
        return Reposition::Nothing;
    }
    let Some((row, position, direction)) = row else {
        return Reposition::Approach;
    };
    let (spot, facing) = compute_sync_placement(&row, position, direction);
    // CALL 0x0067A000 at 0x00743768.
    if perception::distance_2d(spot, creature) <= per_space {
        Reposition::Nothing
    } else {
        Reposition::Spot { spot, facing }
    }
}

/// The phase of sub-action 53 (its int 3): 0 Enter, 1 the pose, 2 Exit.
pub const ENTER: u8 = 0;
pub const POSE: u8 = 1;
pub const EXIT: u8 = 2;

/// The table sub-action 53 reads: 124 for a creature partner, else 123.
pub fn table_of(partner_is_creature: bool) -> i32 {
    if partner_is_creature {
        crate::tables::synccreatureanimations::ID
    } else {
        crate::tables::syncplaceableanimations::ID
    }
}

/// Whether this creature takes the plain columns (Enter, Pose<n>, Exit): the initiator, or when the partner is not a
/// creature; the creature that is the partner takes the Sync ones.
pub fn first_side(initiator: bool, partner_is_creature: bool) -> bool {
    initiator || !partner_is_creature
}

/// The column of a phase's clip (`CSSubActionHandler::GetInteractionAnimation` 0x007A4BC0): `first` the plain family, else
/// the Sync one. The pose phase formats `pose%s%d` for whatever pose it is given (0x007A4CC2, no range check), so a pose the
/// table has no column for reads no cell and gives 0, as does a phase past Exit (column hash 0, 0x007A4C2C).
pub fn column(first: bool, phase: u8, pose: i32) -> Option<String> {
    Some(match (phase, first) {
        (ENTER, true) => "Enter".to_owned(),
        (ENTER, false) => "EnterSync".to_owned(),
        (POSE, _) => format!("Pose{}{pose}", if first { "" } else { "Sync" }),
        (EXIT, true) => "Exit".to_owned(),
        (EXIT, false) => "ExitSync".to_owned(),
        _ => return None,
    })
}

/// The animation id (a row of the animation tables) of a phase's clip, 0 where the table has none: 0x007A4BC0's cell of the
/// row and column (the table's slot +0x28, its out value set to 0 first).
/// A table that is neither interaction table has none.
pub fn clip_of(data: &dyn Data, table: i32, first: bool, phase: u8, id: i32, pose: i32) -> i32 {
    use crate::tables::{synccreatureanimations, syncplaceableanimations};
    let columns = match table {
        synccreatureanimations::ID => &synccreatureanimations::INTERACTION,
        syncplaceableanimations::ID => &syncplaceableanimations::INTERACTION,
        _ => return 0,
    };
    match (phase, first) {
        (ENTER, true) => (columns.enter)(data, id),
        (ENTER, false) => (columns.enter_sync)(data, id),
        (POSE, _) => columns.pose(data, !first, pose, id),
        (EXIT, true) => (columns.exit)(data, id),
        (EXIT, false) => (columns.exit_sync)(data, id),
        // A phase past Exit: the column hash 0 (0x007A4C1A) names no column.
        _ => 0,
    }
}

/// Every clip a row of the table may play for this side, to be made ready before the phases run.
pub fn clips_of(data: &dyn Data, table: i32, first: bool, id: i32) -> Vec<i32> {
    let mut rows: Vec<i32> = [(ENTER, 0), (POSE, 1), (POSE, 2), (POSE, 3), (EXIT, 0)]
        .into_iter()
        .map(|(phase, pose)| clip_of(data, table, first, phase, id, pose))
        .filter(|a| *a > 0)
        .collect();
    rows.dedup();
    rows
}

/// A clip a phase hands a creature to play (`PlayClipWithPlacement` 0x007A6C10): its row, whether it is placed against the
/// other creature or placeable (`ComputeClipPlacement` 0x007A5A30), and the record's initiator byte (+4) for that placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhaseClip {
    pub row: i32,
    pub placed: bool,
    pub initiator: bool,
}

/// What a phase plays ([`interact_with_object_clips`]): the actor's row (which also times the phase), the actor's play,
/// and a creature partner's play of the other side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhaseClips {
    pub row: i32,
    pub own: Option<PhaseClip>,
    pub partner: Option<PhaseClip>,
}

/// `CSSubActionHandler::InteractWithObject` (0x007A6EA0) at 0x007A6EE2: the partner (object 0) looked up each step; gone,
/// the command fails with TARGET_DESTROYED (0x007A6EED), else whether it is a creature (its slot +0x10, 0x007A6F08).
pub fn interact_with_object_partner(world: &World, partner: u32) -> Result<bool, i32> {
    world
        .get(partner)
        .map(|p| p.kind == crate::world::state::object::ObjectType::Creature)
        .ok_or(crate::game::combat::attack::TARGET_DESTROYED)
}

/// `CSSubActionHandler::InteractWithObject` (0x007A6EA0) from 0x007A709D: the clips a phase plays. The actor's row is its
/// side's cell (0x007A70C0; 0 fails the command with INVALID_DATA, 0x007A70D0). With a creature partner, both plays happen
/// only when the actor is not already playing that row (`GetPlayingAnimation`, 0x007A7198). In that case the actor's side
/// is the initiator flag (flag 2, 0x007A71B0), and the partner plays the other side's cell of the same row and pose
/// (0x007A723F). With any other partner the actor always plays, as the first side, and no partner clip is played. Each
/// play is placed in the Enter phase for the side that is the initiator (0x007A71ED, 0x007A724B). The exe also passes the
/// partner a row of 0; that play is not returned here.
pub fn interact_with_object_clips(
    data: &dyn Data,
    partner_is_creature: bool,
    initiator: bool,
    phase: u8,
    id: i32,
    pose: i32,
    playing: i32,
) -> Result<PhaseClips, i32> {
    let table = table_of(partner_is_creature);
    let row = clip_of(data, table, first_side(initiator, partner_is_creature), phase, id, pose);
    if row == 0 {
        return Err(super::INVALID_DATA);
    }
    let (plays, side) = if partner_is_creature {
        (playing != row, initiator)
    } else {
        (true, true)
    };
    let own = plays.then_some(PhaseClip {
        row,
        placed: side && phase == ENTER,
        initiator: side,
    });
    let partner = (plays && partner_is_creature)
        .then(|| PhaseClip {
            row: clip_of(data, table, !side, phase, id, pose),
            placed: !side && phase == ENTER,
            initiator: !side,
        })
        .filter(|p| p.row != 0);
    Ok(PhaseClips { row, own, partner })
}

/// What sub-action 53's step asks of the host.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// The phase playing is not over.
    Wait,
    /// Play this phase's clip (the host times it: [`phase_seconds`]).
    Play(u8),
    /// End the command with this status (1, or 2 for COMMAND_LOOPING).
    End(i32),
}

/// Sub-action 53's state between steps: its ints 0 and 1 (the interaction and pose it plays), int 3 (the phase) and flag 0
/// (begun).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Interaction {
    id: i32,
    pose: i32,
    phase: u8,
    begun: bool,
}

impl Interaction {
    /// The phase playing.
    pub fn phase(&self) -> u8 {
        self.phase
    }

    /// One step (0x007A6EA0): `id`, `pose`, `loops` and `play_exit` as the creature holds them now (a later
    /// InteractWithObject changes them under way), `finished` whether the playing phase's time is up.
    ///
    /// Not ported: the null owner or sub-action data (-3, 0x007A6EC4), which sub-action 53's one queuer (`InteractStart`
    /// 0x00743690, [`begin`]) never gives; the creature's own copy of the asks (+0xC74..+0xC80, 0x007A6F5C) and its
    /// write-back to int 2 and flag 4, which are the command's ints and flags the host reads each step ([`asks`]); and the
    /// controller off and manual placement set again on each restart (0x007A7130), which [`controller_off`] did when the
    /// play began.
    pub fn step(&mut self, id: i32, pose: i32, loops: i32, play_exit: bool, finished: bool) -> Step {
        let id_changed = self.begun && id != self.id;
        // A changed row starts at Enter; a changed pose in the pose phase plays the phase again.
        if !self.begun || id_changed || (self.phase == POSE && pose != self.pose) {
            if !self.begun || id_changed {
                self.phase = ENTER;
            }
            (self.id, self.pose, self.begun) = (id, pose, true);
            return Step::Play(self.phase);
        }
        if !finished {
            return Step::Wait;
        }
        let ended = match self.phase {
            // Enter done: no pose with no loops or no pose to play; it is handled as a pose phase that ended.
            ENTER if loops != 0 && pose > 0 => {
                self.phase = POSE;
                return Step::Play(POSE);
            }
            ENTER => POSE,
            other => other,
        };
        match ended {
            POSE if loops < 0 => Step::End(super::LOOPING),
            POSE if play_exit => {
                self.phase = EXIT;
                Step::Play(EXIT)
            }
            POSE | EXIT => Step::End(super::SUCCESSFUL),
            _ => Step::End(super::INVALID_DATA),
        }
    }
}

/// A phase's time: a looping clip's length times the loops, else the clip's step length; never below 0 (a negative loops
/// count gives a negative time, which the sub-action's RemainingMs reports as 0).
pub fn phase_seconds(looping: bool, length: f32, step_length: f32, loops: i32) -> f32 {
    if looping {
        (length * loops as f32).max(0.0)
    } else {
        step_length.max(0.0)
    }
}

/// The clips an interact command may play on its creature, for a host that loads them before the command runs: the rows
/// [`clips_of`] gives for the command's interaction, its table by whether the partner is a creature and its side by the
/// initiator flag ([`first_side`]).
pub fn clip_rows(world: &World, data: &dyn Data, command: &CommandData) -> Vec<i32> {
    let partner_creature = command
        .objects
        .first()
        .and_then(|p| world.get(*p))
        .is_some_and(|p| p.kind == crate::world::state::object::ObjectType::Creature);
    let (id, ..) = asks(command);
    let first = first_side(command.flag(FLAG_INITIATOR), partner_creature);
    clips_of(data, table_of(partner_creature), first, id)
}

/// The interaction a command asks for: its id, pose and loops (ints 0 to 2) and whether to play the exit (flag 4).
pub fn asks(c: &CommandData) -> (i32, i32, i32, bool) {
    let int = |i: usize| c.ints.get(i).copied().unwrap_or(0);
    (
        int(0),
        int(1),
        int(2),
        c.flags.get(FLAG_PLAY_EXIT).copied().unwrap_or(false),
    )
}

/// The clips an actor's interaction makes its creature partner play: `InteractWithObject` (0x007A6EA0) plays the partner's
/// clip of the other side in the actor's own step (CALL 0x007A7206), so the actor's step readies the rows of the family it
/// does not take (`first_side` of the actor, inverted) in the creature table, whether or not the partner has a command of its
/// own. Asked of the one actor whose step it is, for its interact command under way or waiting; none for another command, a
/// partner that is no creature, or the actor itself.
pub fn partner_rows(world: &World, actor: u32, data: &dyn Data) -> Option<(u32, Vec<i32>)> {
    let o = world.orders(actor)?;
    let command = o.current.as_ref().or(o.commands.front())?;
    if command.kind != crate::game::commands::INTERACT {
        return None;
    }
    let partner = *command.objects.first()?;
    if partner == actor
        || !world
            .get(partner)
            .is_some_and(|p| p.kind == crate::world::state::object::ObjectType::Creature)
    {
        return None;
    }
    let (row, ..) = asks(command);
    let own_side = first_side(command.flag(FLAG_INITIATOR), true);
    Some((
        partner,
        clips_of(data, crate::tables::synccreatureanimations::ID, !own_side, row),
    ))
}

/// Where the creature is turned once it has walked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    /// To a facing (sub-action 42): the way on the ground (the facing's x and y, its z dropped), as `TurnToward` (0x007A51F0)
    /// takes it.
    Facing(Vec3),
    /// To the partner (sub-action 39).
    Partner,
}

/// The start (0x00743690) as the reposition chooses it: the walk's goal (sub-actions 14 and 15, within 0.1 m) and the turn
/// that follows it; none where the creature does not walk. `partner` is the partner's position, which an approach goes to.
pub fn plan_start(choice: Reposition, partner: Vec3) -> Option<(Vec3, Turn)> {
    match choice {
        Reposition::Nothing => None,
        Reposition::Spot { spot, facing } => Some((spot, Turn::Facing(Vec3::new(facing.x, facing.y, 0.0)))),
        Reposition::Approach => Some((partner, Turn::Partner)),
    }
}

/// An interaction's sync animation under way on a creature (sub-action 53's data): its partner (object 0), whether its
/// first run has taken the controller out of the way, the phases' sequence and when the phase playing is over.
#[derive(Clone, Debug)]
pub struct Interacting {
    pub partner: u32,
    /// Its first run made: the controller off and the creature placed by hand ([`controller_off`]).
    pub playing: bool,
    pub sequence: Interaction,
    /// When the phase playing is over.
    pub ends: f32,
}

impl Interacting {
    /// The sync animation with `partner`, its first run not yet made.
    pub fn new(partner: u32) -> Self {
        Self {
            partner,
            playing: false,
            sequence: Interaction::default(),
            ends: 0.0,
        }
    }

    /// The data a save writes: object 0 the partner. Its phases begin again at a load.
    pub(crate) fn write(&self, record: &mut crate::game::commands::Subaction) {
        record.data.set_objects(vec![self.partner]);
    }

    /// The sync animation a save's record holds, from its first phase.
    pub(crate) fn read(record: &crate::game::commands::Subaction) -> Self {
        Self::new(
            record
                .data
                .objects()
                .first()
                .copied()
                .unwrap_or(crate::scripting::value::OBJECT_INVALID),
        )
    }
}

/// The start (`Commands::InteractStart` 0x00743690): the partner and the walk it queues with the turn after it
/// ([`plan_start`]), or the status it ends with at once (a start that finds no partner data completes with success; a
/// partner gone is the animation's -7).
pub fn begin(
    world: &World,
    tables: &dyn Data,
    object: u32,
    command: &CommandData,
) -> Result<(u32, Option<(Vec3, Turn)>), i32> {
    let Some(&partner) = command.objects.first() else {
        return Err(crate::game::commands::SUCCESSFUL);
    };
    let (Some(p), Some(me)) = (world.get(partner), world.model_state(object)) else {
        return Err(crate::game::combat::attack::TARGET_DESTROYED);
    };
    let (Some(p_place), Some(me_place)) = (world.place(partner), world.place(object)) else {
        return Err(crate::game::combat::attack::TARGET_DESTROYED);
    };
    let (id, ..) = asks(command);
    let row = (p.kind == crate::world::state::object::ObjectType::Placeable)
        .then(|| sync_placement(tables, id))
        .flatten()
        .map(|r| (r, p_place.position, p_place.orientation));
    let per_space = reach::per_space_of(tables, me.appearance);
    let choice = reposition(command.flag(FLAG_SKIP), row, me_place.position, per_space);
    Ok((partner, plan_start(choice, p_place.position)))
}

/// Sub-action 53's first run (0x007A6EA0) takes the creature's controller out of the way: the interaction count 0
/// (`SetControllerInteractionCount(0)`, CALL 0x0069EBB0 at 0x007A7130) and the manual placement flag set (+0x420, the store
/// at 0x007A7139, [`Placement::manual`](crate::world::state::object::Placement::manual)). [`interact_end`] gives both back.
pub fn controller_off(world: &mut World, object: u32) {
    movement::set_controller_interaction_count(world, object, 0);
    if let Some(o) = world.place_mut(object) {
        o.placement.manual = true;
    }
}

/// `Commands::InteractEnd` (0x007472E0), the interact command's end handler, run by every end of it whatever the status (a
/// clear's, a failure's, a success's) before `EndShared` (0x00746900, at 0x0074731F): for an object that is a creature (its
/// slot +0x10, 0x007472FD) the controller counted in again (`SetControllerInteractionCount(1)`, CALL 0x0069EBB0 at 0x00747309)
/// and its manual placement ended (slot +0x178, `EndManualPlacement` 0x006BA870, at 0x00747318), which snaps it to the
/// ground where sub-action 53 had set it ([`controller_off`]). Nothing for an object that is no creature.
///
/// Left: the tests of a null object (0x007472EB) and a null command (0x007472F1). The one caller,
/// `World::command_completed`, passes the object whose command ended and that command.
pub fn interact_end(world: &mut World, tables: &dyn Data, object: u32) {
    if world
        .get(object)
        .is_none_or(|o| o.kind != crate::world::state::object::ObjectType::Creature)
    {
        return;
    }
    movement::set_controller_interaction_count(world, object, 1);
    world.end_manual_placement(tables, object);
}
