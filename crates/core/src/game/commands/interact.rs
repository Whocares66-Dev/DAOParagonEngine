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
//! The host passes the partner's +0x130 as it holds it (`Object::orientation`).

use super::CommandData;
use crate::math::{Quat, Vec3};
use crate::world::game::Data;

/// syncplaceableanimations (0x7B): a placeable partner's rows (Enter, Pose1..3, Exit, and the placement columns).
pub const TABLE_SYNC_PLACEABLE: i32 = 123;
/// synccreatureanimations (0x7C): a creature partner's (also the Sync columns).
pub const TABLE_SYNC_CREATURE: i32 = 124;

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
    let float = |column: &str| data.m2da_float(TABLE_SYNC_PLACEABLE, column, row, "");
    // `0.0 < Percentage` or false (`FCOM`, `TEST AH,0x41` at 0x005CA7FC): a NaN is no row either.
    float("Percentage").filter(|&pct| pct > 0.0)?;
    Some(SyncPlacement {
        angle_atk: float("AngleATK")?,
        angle_targ: float("AngleTarg")?,
        distance: float("Distance")?,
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
    if crate::game::combat::perception::distance_2d(spot, creature) <= per_space {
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
        TABLE_SYNC_CREATURE
    } else {
        TABLE_SYNC_PLACEABLE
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
pub fn clip_of(data: &dyn Data, table: i32, first: bool, phase: u8, id: i32, pose: i32) -> i32 {
    column(first, phase, pose)
        .and_then(|c| data.m2da_int(table, &c, id, ""))
        .unwrap_or(0)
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
pub fn interact_with_object_partner(world: &crate::world::World, partner: u32) -> Result<bool, i32> {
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
pub fn clip_rows(world: &crate::world::World, data: &dyn Data, command: &CommandData) -> Vec<i32> {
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
pub fn partner_rows(world: &crate::world::World, actor: u32, data: &dyn Data) -> Option<(u32, Vec<i32>)> {
    let o = world.get(actor)?;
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
    Some((partner, clips_of(data, TABLE_SYNC_CREATURE, !own_side, row)))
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

/// Where an interact command is: walking to its spot, turning, or playing its animation (sub-action 53).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Walking,
    Turning,
    Playing,
}

/// The start (0x00743690) as the reposition chooses it: the stage the command begins in, the turn that follows the walk, and the
/// walk's goal (sub-actions 14 and 15, within 0.1 m); `partner` is the partner's position, which an approach goes to.
pub fn plan_start(choice: Reposition, partner: Vec3) -> (Stage, Option<Turn>, Option<Vec3>) {
    match choice {
        Reposition::Nothing => (Stage::Playing, None, None),
        Reposition::Spot { spot, facing } => (
            Stage::Walking,
            Some(Turn::Facing(Vec3::new(facing.x, facing.y, 0.0))),
            Some(spot),
        ),
        Reposition::Approach => (Stage::Walking, Some(Turn::Partner), Some(partner)),
    }
}

/// The way the walk's end turns the creature to (`here` its place): none for no turn; for the partner, the unit way to its
/// turn goal (`partner`, [`crate::game::combat::attack::turn_toward::turn_goal`]) as `TurnToObject` (0x007A69E0) hands it to `TurnToward`
/// ([`crate::game::combat::attack::turn_toward::turn_to_object_way`]), or the outer none where the object is gone (sub-action 39: the object gone, -1).
pub fn turn_way(turn: Option<Turn>, partner: Option<Vec3>, here: Vec3) -> Option<Option<Vec3>> {
    match turn {
        None => Some(None),
        Some(Turn::Facing(way)) => Some(Some(way)),
        Some(Turn::Partner) => {
            partner.map(|p| Some(crate::game::combat::attack::turn_toward::turn_to_object_way(p, here)))
        }
    }
}

/// An interact command under way on a creature: its command, its partner, where its walk goes, its stage, the turn that follows
/// the walk, the phases of its sync animation and when the phase playing is over.
pub struct Interacting {
    pub command: u64,
    pub partner: u32,
    /// The walk's goal, kept for the debug line saying where the walk ended against it.
    pub spot: Option<Vec3>,
    pub stage: Stage,
    pub turn: Option<Turn>,
    pub sequence: Interaction,
    /// When the phase playing is over.
    pub ends: f32,
}

/// What the end of an interaction's walk does next ([`Interacting::after_walk`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AfterWalk {
    /// Sub-action 39: the partner gone, -1.
    Failed,
    /// The standing turn to this way (sub-action 42 or 39), the animation after it.
    Turn(Vec3),
    /// Sub-action 53 begins: the controller off ([`controller_off`]).
    Play,
    /// The animation is under way already.
    Nothing,
}

/// The start (`Commands::InteractStart` 0x00743690): the command's state and the goal of the walk it queues (sub-actions 14 and
/// 15, within 0.1 m), or the status it ends with at once (a start that finds no partner data completes with success; a partner
/// gone is the approach's or the animation's -7).
pub fn begin(
    world: &crate::world::World,
    data: Option<&dyn Data>,
    object: u32,
    command: &CommandData,
) -> Result<(Interacting, Option<Vec3>), i32> {
    let Some(&partner) = command.objects.first() else {
        return Err(crate::game::commands::SUCCESSFUL);
    };
    let (Some(p), Some(me)) = (world.get(partner), world.get(object)) else {
        return Err(crate::game::combat::attack::TARGET_DESTROYED);
    };
    let (id, ..) = asks(command);
    let row = (p.kind == crate::world::state::object::ObjectType::Placeable)
        .then(|| data.and_then(|d| sync_placement(d, id)))
        .flatten()
        .map(|r| (r, p.position, p.orientation));
    let per_space = crate::game::combat::attack::reach::per_space_of(data, me.appearance);
    let choice = reposition(command.flag(FLAG_SKIP), row, me.position, per_space);
    let (stage, turn, goal) = plan_start(choice, p.position);
    let st = Interacting {
        command: command.id,
        partner,
        spot: goal,
        stage,
        turn,
        sequence: Interaction::default(),
        ends: 0.0,
    };
    Ok((st, goal))
}

/// Sub-action 53's first run (0x007A6EA0) takes the creature's controller out of the way: the interaction count 0
/// (`SetControllerInteractionCount(0)`, CALL 0x0069EBB0 at 0x007A7130) and the manual placement flag set (+0x420, the store
/// at 0x007A7139, [`crate::ai::movement::MANUAL_PLACEMENT`]). [`interact_end`] gives both back.
pub fn controller_off(world: &mut crate::world::World, object: u32) {
    crate::ai::movement::set_controller_interaction_count(world, object, 0);
    if let Some(o) = world.get_mut(object) {
        o.state.insert(crate::ai::movement::MANUAL_PLACEMENT, 1);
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
pub fn interact_end(world: &mut crate::world::World, object: u32) {
    if world
        .get(object)
        .is_none_or(|o| o.kind != crate::world::state::object::ObjectType::Creature)
    {
        return;
    }
    crate::ai::movement::set_controller_interaction_count(world, object, 1);
    world.end_manual_placement(object);
}

impl Interacting {
    /// Whether sub-action 53 has begun (the controller off, manual placement set).
    pub fn playing(&self) -> bool {
        self.stage == Stage::Playing
    }

    /// The walk is done (or none was needed), the creature at `here`: the turn, then the animation. The turn to the partner is
    /// `TurnToObject`'s (0x007A69E0): `partner_goal` its position for a ranged owner, else its strike point
    /// ([`crate::game::combat::attack::turn_toward::turn_goal`]); none where the partner is gone or the owner dead (-1).
    pub fn after_walk(&mut self, partner_goal: Option<Vec3>, here: Vec3) -> AfterWalk {
        match self.stage {
            Stage::Walking => {
                let Some(way) = turn_way(self.turn, partner_goal, here) else {
                    return AfterWalk::Failed;
                };
                match way {
                    Some(a) => {
                        self.stage = Stage::Turning;
                        AfterWalk::Turn(a)
                    }
                    None => {
                        self.stage = Stage::Playing;
                        AfterWalk::Play
                    }
                }
            }
            Stage::Turning => {
                self.stage = Stage::Playing;
                AfterWalk::Play
            }
            Stage::Playing => AfterWalk::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(distance: f32, atk: f32, targ: f32) -> SyncPlacement {
        SyncPlacement {
            angle_atk: atk,
            angle_targ: targ,
            distance,
        }
    }

    fn near3(a: Vec3, b: Vec3) -> bool {
        let d = a - b;
        d.x.abs() < 1e-4 && d.y.abs() < 1e-4 && d.z.abs() < 1e-4
    }

    #[test]
    fn the_spot_is_distance_along_the_direction_and_the_facing_opposite() {
        // The shipped rows have both angles 0 (Sitting: 1.37): the facing is the orientation turned by the half turn alone.
        let (spot, facing) = compute_sync_placement(
            &row(1.37, 0.0, 0.0),
            Vec3::new(10.0, 20.0, 1.0),
            Vec3::new(0.0, 1.0, 0.0),
        );
        assert!(near3(spot, Vec3::new(10.0, 21.37, 1.0)));
        assert_eq!(SYNC_FACING_TURN, 180.0);
        assert!(near3(facing, Vec3::new(0.0, -1.0, 0.0)));
    }

    #[test]
    fn the_angles_turn_the_direction_by_minus_targ_and_180_minus_atk() {
        // AngleTarg 90 turns the direction -90 degrees (clockwise): +y becomes +x.
        let (spot, facing) = compute_sync_placement(
            &row(2.0, 90.0, 90.0),
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        );
        assert!(near3(spot, Vec3::new(2.0, 0.0, 0.0)));
        // 180 - 90 = 90 counter-clockwise: +y becomes -x.
        assert!(near3(facing, Vec3::new(-1.0, 0.0, 0.0)));
        // AngleTarg -90 turns it counter-clockwise: +y becomes -x.
        let (spot, _) = compute_sync_placement(
            &row(2.0, 0.0, -90.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        );
        assert!(near3(spot, Vec3::new(-1.0, 1.0, 0.0)));
    }

    #[test]
    fn a_tilted_orientation_lifts_or_lowers_the_spot_by_distance_times_its_z() {
        // The yaw keeps z: the spot's height is the partner's plus Distance times the orientation's z.
        let (spot, _) =
            compute_sync_placement(&row(2.0, 0.0, 90.0), Vec3::new(0.0, 0.0, 5.0), Vec3::new(0.0, 0.6, 0.8));
        assert!(near3(spot, Vec3::new(1.2, 0.0, 6.6)));
        let (spot, _) =
            compute_sync_placement(&row(2.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 5.0), Vec3::new(0.0, 0.6, -0.8));
        assert!(near3(spot, Vec3::new(0.0, 1.2, 3.4)));
    }

    #[test]
    fn an_orientation_not_unit_scales_the_offset() {
        // Not normalized: an orientation of length 2 puts the spot twice Distance away; one of length 0 on the partner.
        let (spot, _) = compute_sync_placement(&row(1.5, 0.0, 0.0), Vec3::new(3.0, 4.0, 0.0), Vec3::new(0.0, 2.0, 0.0));
        assert!(near3(spot, Vec3::new(3.0, 7.0, 0.0)));
        let (spot, facing) = compute_sync_placement(
            &row(1.5, 30.0, 45.0),
            Vec3::new(3.0, 4.0, 1.0),
            Vec3::new(0.0, 0.0, 0.0),
        );
        assert!(near3(spot, Vec3::new(3.0, 4.0, 1.0)));
        assert!(near3(facing, Vec3::new(0.0, 0.0, 0.0)));
    }

    #[test]
    fn the_facing_keeps_the_orientations_z_and_length() {
        // 180 - 90 = 90: (0, 2, 0.5) turns to (-2, 0, 0.5), neither flattened nor normalized.
        let (_, facing) = compute_sync_placement(&row(1.0, 90.0, 0.0), Vec3::ZERO, Vec3::new(0.0, 2.0, 0.5));
        assert!(near3(facing, Vec3::new(-2.0, 0.0, 0.5)));
    }

    #[test]
    fn distance_and_targ_move_only_the_spot_and_atk_only_the_facing() {
        let base = compute_sync_placement(
            &row(1.0, 30.0, 10.0),
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 1.0, 0.0),
        );
        let other = compute_sync_placement(
            &row(4.0, 30.0, 70.0),
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 1.0, 0.0),
        );
        assert_eq!(base.1, other.1);
        assert_ne!(base.0, other.0);
        let turned_atk = compute_sync_placement(
            &row(1.0, 120.0, 10.0),
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.0, 1.0, 0.0),
        );
        assert_eq!(base.0, turned_atk.0);
        assert_ne!(base.1, turned_atk.1);
    }

    struct Table;
    impl Data for Table {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, row, column) {
                (123, 1, "Enter") => Some(969),
                (123, 1, "Pose1") => Some(912),
                (123, 1, "Exit") => Some(911),
                (124, 1, "EnterSync") => Some(920),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, row, column) {
                (123, 1, "Percentage") => Some(0.15),
                (123, 1, "Distance") => Some(1.37),
                (123, 1, "AngleATK" | "AngleTarg") => Some(0.0),
                (123, 0, "Percentage") => Some(0.0),
                (123, 0, _) => Some(1.0),
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    #[test]
    fn a_row_places_only_with_a_percentage() {
        assert_eq!(sync_placement(&Table, 1), Some(row(1.37, 0.0, 0.0)));
        assert_eq!(sync_placement(&Table, 0), None);
        assert_eq!(sync_placement(&Table, 7), None);
    }

    #[test]
    fn the_reposition_follows_the_spot_the_skip_and_the_personal_space() {
        let placed = Some((row(1.0, 0.0, 0.0), Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0)));
        assert_eq!(
            reposition(true, placed, Vec3::new(5.0, 5.0, 0.0), 0.5),
            Reposition::Nothing
        );
        // The spot is (0, 1): within PersonalSpace of it, nothing; farther, a move and a turn.
        assert_eq!(
            reposition(false, placed, Vec3::new(0.0, 1.3, 0.0), 0.5),
            Reposition::Nothing
        );
        assert_eq!(
            reposition(false, placed, Vec3::new(3.0, 1.0, 0.0), 0.5),
            Reposition::Spot {
                spot: Vec3::new(0.0, 1.0, 0.0),
                facing: compute_sync_placement(&row(1.0, 0.0, 0.0), Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0)).1
            }
        );
        // No usable row (a creature partner, or a placeable that has none): the approach.
        assert_eq!(reposition(false, None, Vec3::ZERO, 0.5), Reposition::Approach);
        assert_eq!(
            reposition(
                false,
                sync_placement(&Table, 0).map(|r| (r, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0))),
                Vec3::new(3.0, 3.0, 3.0),
                0.5
            ),
            Reposition::Approach
        );
    }

    /// Sub-action 39 (`TurnToObject` 0x007A69E0): the unit way (`Vector3::Normalized` at 0x007A6AB5) to the partner's goal
    /// from where the walk ended; +x for a goal on the creature; none where the partner is gone (-1, 0x007A6A44); no turn
    /// where none was planned.
    #[test]
    fn turn_to_object_0x007a69e0_the_turn_to_the_partner_is_the_unit_way_to_it() {
        let here = Vec3::new(1.0, 1.0, 2.0);
        let way = turn_way(Some(Turn::Partner), Some(Vec3::new(4.0, 5.0, 2.0)), here);
        assert!(near3(way.unwrap().unwrap(), Vec3::new(0.6, 0.8, 0.0)), "{way:?}");
        assert_eq!(
            turn_way(Some(Turn::Partner), Some(here), here),
            Some(Some(Vec3::new(1.0, 0.0, 0.0)))
        );
        assert_eq!(turn_way(Some(Turn::Partner), None, here), None);
        assert_eq!(turn_way(None, None, here), Some(None));
        // The walk's end goes on to that turn, or fails with the partner gone.
        let walked = || Interacting {
            command: 1,
            partner: 2,
            spot: None,
            stage: Stage::Walking,
            turn: Some(Turn::Partner),
            sequence: Interaction::default(),
            ends: 0.0,
        };
        let mut st = walked();
        assert_eq!(
            st.after_walk(Some(Vec3::new(1.0, 3.0, 2.0)), here),
            AfterWalk::Turn(Vec3::new(0.0, 1.0, 0.0))
        );
        assert_eq!(st.stage, Stage::Turning);
        assert_eq!(walked().after_walk(None, here), AfterWalk::Failed);
    }

    #[test]
    fn the_turn_after_the_walk_is_the_angle_of_the_facings_x_and_y() {
        // A tilted orientation (0, 0.6, 0.8): the facing (0, -0.6, 0.8) turns the creature to face -y, its z ignored.
        let placed = Some((row(1.0, 0.0, 0.0), Vec3::ZERO, Vec3::new(0.0, 0.6, 0.8)));
        let choice = reposition(false, placed, Vec3::new(5.0, 5.0, 0.0), 0.5);
        let Reposition::Spot { spot, facing } = choice else {
            panic!("a spot beyond the personal space is walked to");
        };
        assert!(near3(spot, Vec3::new(0.0, 0.6, 0.8)));
        assert!(near3(facing, Vec3::new(0.0, -0.6, 0.8)));
        let (stage, turn, goal) = plan_start(choice, Vec3::ZERO);
        assert_eq!((stage, goal), (Stage::Walking, Some(spot)));
        let Some(Turn::Facing(way)) = turn else {
            panic!("the walk ends with a turn to the facing");
        };
        // Facing -y on the ground, a half turn from the model's +y.
        assert!(near3(way, Vec3::new(0.0, -0.6, 0.0)));
        assert!((way.to_angle().abs() - 180.0).abs() < 1e-3);
    }

    /// `Commands::InteractStart` (0x00743690) compares `Distance2D` (CALL 0x0067A000 at 0x00743768) from the spot to
    /// the creature with its PersonalSpace: on the ground alone, and exactly at it there is no reposition.
    #[test]
    fn the_reposition_measures_the_spot_on_the_ground_inclusive() {
        let placed = Some((row(1.0, 0.0, 0.0), Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0)));
        // The spot is (0, 1, 0): 0.5 away on the ground, 30 above.
        assert_eq!(
            reposition(false, placed, Vec3::new(0.0, 1.5, 30.0), 0.5),
            Reposition::Nothing
        );
        assert!(matches!(
            reposition(false, placed, Vec3::new(0.0, 1.75, 0.0), 0.5),
            Reposition::Spot { .. }
        ));
    }

    #[test]
    fn the_columns_follow_the_side_and_the_pose() {
        let names = |first| {
            [(ENTER, 0), (POSE, 1), (POSE, 2), (POSE, 3), (EXIT, 0)].map(|(p, pose)| column(first, p, pose).unwrap())
        };
        assert_eq!(names(true), ["Enter", "Pose1", "Pose2", "Pose3", "Exit"]);
        assert_eq!(
            names(false),
            ["EnterSync", "PoseSync1", "PoseSync2", "PoseSync3", "ExitSync"]
        );
        // The initiator, and anyone with a placeable partner, are the first side; a creature partner the other.
        assert!(first_side(true, true) && first_side(false, false) && first_side(true, false));
        assert!(!first_side(false, true));
        assert_eq!((table_of(false), table_of(true)), (123, 124));
    }

    #[test]
    fn a_clip_is_the_cell_or_zero() {
        assert_eq!(clip_of(&Table, 123, true, ENTER, 1, 1), 969);
        assert_eq!(clip_of(&Table, 123, true, POSE, 1, 1), 912);
        assert_eq!(clip_of(&Table, 123, true, POSE, 1, 2), 0);
        assert_eq!(clip_of(&Table, 124, false, ENTER, 1, 1), 920);
        assert_eq!(clips_of(&Table, 123, true, 1), [969, 912, 911]);
    }

    /// A table of every column 0x007A4BC0 may name, each cell its own value, row 5 only, in both sync tables.
    struct Cells;
    impl Data for Cells {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if !(table == TABLE_SYNC_PLACEABLE || table == TABLE_SYNC_CREATURE) || row != 5 {
                return None;
            }
            Some(match column {
                "Enter" => 10,
                "EnterSync" => 11,
                "Pose0" => 20,
                "Pose1" => 21,
                "Pose2" => 22,
                "Pose4" => 24,
                "Pose-1" => 29,
                "PoseSync0" => 30,
                "PoseSync2" => 32,
                "PoseSync7" => 37,
                "Exit" => 40,
                "ExitSync" => 41,
                _ => return None,
            })
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// Phase 0: the flag set reads Enter (0x90674659), clear EnterSync (0x57BC1D1B), 0x007A4CF5..0x007A4D06.
    #[test]
    fn get_interaction_animation_enter_reads_enter_or_enter_sync() {
        assert_eq!(clip_of(&Cells, TABLE_SYNC_PLACEABLE, true, ENTER, 5, 1), 10);
        assert_eq!(clip_of(&Cells, TABLE_SYNC_CREATURE, false, ENTER, 5, 1), 11);
    }

    /// Phase 1: `pose%s%d` (0x007A4CC2), "sync" put in only with the flag clear (0x007A4C57..0x007A4C8D).
    #[test]
    fn get_interaction_animation_pose_reads_pose_n_or_pose_sync_n() {
        assert_eq!(column(true, POSE, 2).as_deref(), Some("Pose2"));
        assert_eq!(column(false, POSE, 2).as_deref(), Some("PoseSync2"));
        assert_eq!(clip_of(&Cells, TABLE_SYNC_PLACEABLE, true, POSE, 5, 2), 22);
        assert_eq!(clip_of(&Cells, TABLE_SYNC_CREATURE, false, POSE, 5, 2), 32);
        // The plain side never reads the Sync column, nor the other the plain one.
        assert_eq!(clip_of(&Cells, TABLE_SYNC_PLACEABLE, true, POSE, 5, 7), 0);
        assert_eq!(clip_of(&Cells, TABLE_SYNC_CREATURE, false, POSE, 5, 1), 0);
    }

    /// The pose is formatted as given, with no range check: a table's column for it is read; with none, 0.
    #[test]
    fn get_interaction_animation_pose_has_no_range_check() {
        assert_eq!(column(true, POSE, 0).as_deref(), Some("Pose0"));
        assert_eq!(column(true, POSE, 4).as_deref(), Some("Pose4"));
        assert_eq!(column(true, POSE, -1).as_deref(), Some("Pose-1"));
        assert_eq!(clip_of(&Cells, TABLE_SYNC_PLACEABLE, true, POSE, 5, 0), 20);
        assert_eq!(clip_of(&Cells, TABLE_SYNC_PLACEABLE, true, POSE, 5, 4), 24);
        assert_eq!(clip_of(&Cells, TABLE_SYNC_PLACEABLE, true, POSE, 5, -1), 29);
        assert_eq!(clip_of(&Cells, TABLE_SYNC_CREATURE, false, POSE, 5, 0), 30);
        assert_eq!(clip_of(&Cells, TABLE_SYNC_PLACEABLE, true, POSE, 5, 3), 0);
        assert_eq!(clip_of(&Cells, TABLE_SYNC_PLACEABLE, true, POSE, 5, 9), 0);
    }

    /// Phase 2: the flag set reads Exit, clear ExitSync (0x007A4C32..0x007A4C42).
    #[test]
    fn get_interaction_animation_exit_reads_exit_or_exit_sync() {
        assert_eq!(clip_of(&Cells, TABLE_SYNC_PLACEABLE, true, EXIT, 5, 1), 40);
        assert_eq!(clip_of(&Cells, TABLE_SYNC_CREATURE, false, EXIT, 5, 1), 41);
    }

    /// Any other phase keeps column hash 0 (0x007A4C1A, JNZ 0x007A4D0E), no column: 0.
    #[test]
    fn get_interaction_animation_other_phase_reads_nothing() {
        for phase in [3, 4, 255] {
            assert_eq!(column(true, phase, 1), None);
            assert_eq!(column(false, phase, 1), None);
            assert_eq!(clip_of(&Cells, TABLE_SYNC_PLACEABLE, true, phase, 5, 1), 0);
        }
    }

    /// The result is the asked row's cell, its out value 0 first (0x007A4BFC): a row the table lacks gives 0.
    #[test]
    fn get_interaction_animation_is_the_rows_cell_or_zero() {
        assert_eq!(clip_of(&Cells, TABLE_SYNC_PLACEABLE, true, EXIT, 5, 0), 40);
        assert_eq!(clip_of(&Cells, TABLE_SYNC_PLACEABLE, true, EXIT, 6, 0), 0);
        assert_eq!(clip_of(&Cells, TABLE_SYNC_PLACEABLE, true, ENTER, 0, 0), 0);
    }

    /// The caller readies the poses 1 to 3 (`clips_of`): a table's Pose0 or Pose4 is not among them.
    #[test]
    fn get_interaction_animation_clips_of_reads_the_three_poses() {
        assert_eq!(clips_of(&Cells, TABLE_SYNC_PLACEABLE, true, 5), [10, 21, 22, 40]);
        assert_eq!(clips_of(&Cells, TABLE_SYNC_CREATURE, false, 5), [11, 32, 41]);
    }

    /// Steps an interaction to its end, every phase finishing when asked, and lists what was played.
    fn run(loops: i32, pose: i32, exit: bool) -> (Vec<u8>, i32) {
        let mut i = Interaction::default();
        let mut played = Vec::new();
        let mut finished = false;
        for _ in 0..20 {
            match i.step(1, pose, loops, exit, finished) {
                Step::Play(p) => {
                    played.push(p);
                    finished = true;
                }
                Step::Wait => panic!("a finished phase waits"),
                Step::End(s) => return (played, s),
            }
        }
        panic!("no end");
    }

    #[test]
    fn the_phases_by_loops_and_exit() {
        assert_eq!(run(0, 1, true), (vec![ENTER, EXIT], 1));
        assert_eq!(run(0, 1, false), (vec![ENTER], 1));
        assert_eq!(run(1, 1, true), (vec![ENTER, POSE, EXIT], 1));
        assert_eq!(run(3, 1, false), (vec![ENTER, POSE], 1));
        // No pose to play is as no loops.
        assert_eq!(run(3, 0, true), (vec![ENTER, EXIT], 1));
        // Loops below 0 hold the pose: COMMAND_LOOPING, the exit never played.
        assert_eq!(run(-1, 1, true), (vec![ENTER, POSE], 2));
        assert_eq!(run(-1, 1, false), (vec![ENTER, POSE], 2));
        // Pose < 1 skips the pose phase, and loops below 0 then end looping at once.
        assert_eq!(run(-1, 0, true), (vec![ENTER], 2));
    }

    #[test]
    fn a_phase_not_over_waits_and_a_change_under_way_restarts() {
        let mut i = Interaction::default();
        assert_eq!(i.step(1, 1, 2, true, false), Step::Play(ENTER));
        assert_eq!(i.step(1, 1, 2, true, false), Step::Wait);
        assert_eq!(i.step(1, 1, 2, true, true), Step::Play(POSE));
        assert_eq!(i.step(1, 1, 2, true, false), Step::Wait);
        // Another pose in the pose phase plays that phase again.
        assert_eq!(i.step(1, 2, 2, true, false), Step::Play(POSE));
        // Another interaction starts at Enter.
        assert_eq!(i.step(2, 2, 2, true, false), Step::Play(ENTER));
        // Loops changed to -1 under way: the pose phase ends looping.
        assert_eq!(i.step(2, 2, 2, true, true), Step::Play(POSE));
        assert_eq!(i.step(2, 2, -1, true, true), Step::End(2));
    }

    #[test]
    fn a_phase_lasts_its_clip() {
        assert_eq!(phase_seconds(false, 3.0, 2.5, 4), 2.5);
        assert_eq!(phase_seconds(true, 1.5, 1.0, 4), 6.0);
        assert_eq!(phase_seconds(true, 1.5, 1.0, 0), 0.0);
        assert_eq!(phase_seconds(true, 1.5, 1.0, -1), 0.0);
    }

    #[test]
    fn a_command_asks_for_its_ints_and_exit() {
        let mut c = CommandData {
            ints: vec![3, 2, -1],
            flags: vec![false; 5],
            ..CommandData::default()
        };
        c.flags[FLAG_PLAY_EXIT] = true;
        assert_eq!(asks(&c), (3, 2, -1, true));
    }

    /// 0x007A6EE2..0x007A6F08: the partner gone fails with -7; else whether it is a creature.
    #[test]
    fn interact_with_object_partner_gone_is_target_destroyed() {
        let mut w = crate::world::World::default();
        let creature = w.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        let placeable = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        assert_eq!(interact_with_object_partner(&w, creature), Ok(true));
        assert_eq!(interact_with_object_partner(&w, placeable), Ok(false));
        assert_eq!(
            interact_with_object_partner(&w, 9999),
            Err(crate::game::combat::attack::TARGET_DESTROYED)
        );
    }

    /// Each sync table's Enter and EnterSync distinct, row 5.
    struct Sides;
    impl Data for Sides {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (TABLE_SYNC_PLACEABLE, "Enter", 5) => Some(1),
                (TABLE_SYNC_PLACEABLE, "EnterSync", 5) => Some(2),
                (TABLE_SYNC_CREATURE, "Enter", 5) => Some(3),
                (TABLE_SYNC_CREATURE, "EnterSync", 5) => Some(4),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// 0x007A6F00..0x007A6F36: table 124 for a creature partner, else 123; the plain side for the initiator or any
    /// partner that is no creature.
    #[test]
    fn interact_with_object_table_and_side() {
        let row = |creature, initiator| {
            interact_with_object_clips(&Sides, creature, initiator, ENTER, 5, 0, 0)
                .unwrap()
                .row
        };
        assert_eq!(row(true, true), 3);
        assert_eq!(row(true, false), 4);
        assert_eq!(row(false, true), 1);
        assert_eq!(row(false, false), 1);
    }

    /// 0x007A70EE..0x007A7140: the first step, and a changed row, play Enter.
    #[test]
    fn interact_with_object_first_step_and_new_row_play_enter() {
        let mut i = Interaction::default();
        assert_eq!(i.step(1, 1, 2, true, true), Step::Play(ENTER));
        assert_eq!(i.step(1, 1, 2, true, true), Step::Play(POSE));
        assert_eq!(i.step(4, 1, 2, true, false), Step::Play(ENTER));
        assert_eq!(i.phase(), ENTER);
        // A changed row in Exit also starts over at Enter.
        let mut j = Interaction::default();
        j.step(1, 1, 0, true, false);
        assert_eq!(j.step(1, 1, 0, true, true), Step::Play(EXIT));
        assert_eq!(j.step(2, 1, 0, true, false), Step::Play(ENTER));
    }

    /// 0x007A6FD7..0x007A6FEE: a changed pose replays the pose phase; outside it, it changes nothing.
    #[test]
    fn interact_with_object_changed_pose_replays_the_pose_phase() {
        let mut i = Interaction::default();
        i.step(1, 1, 2, true, false);
        assert_eq!(i.step(1, 2, 2, true, false), Step::Wait);
        assert_eq!(i.step(1, 2, 2, true, true), Step::Play(POSE));
        assert_eq!(i.step(1, 3, 2, true, false), Step::Play(POSE));
        assert_eq!(i.phase(), POSE);
    }

    /// 0x007A702F: time remaining waits.
    #[test]
    fn interact_with_object_waits_while_time_remains() {
        let mut i = Interaction::default();
        i.step(1, 1, 2, true, false);
        for _ in 0..3 {
            assert_eq!(i.step(1, 1, 2, true, false), Step::Wait);
        }
        assert_eq!(i.phase(), ENTER);
    }

    /// 0x007A703D..0x007A704D: Enter goes on to the pose with loops non-zero and a pose above 0; else it is an ended pose.
    #[test]
    fn interact_with_object_enter_goes_to_the_pose_only_with_loops_and_a_pose() {
        assert_eq!(run(2, 1, false), (vec![ENTER, POSE], crate::game::commands::SUCCESSFUL));
        assert_eq!(run(0, 1, true), (vec![ENTER, EXIT], crate::game::commands::SUCCESSFUL));
        assert_eq!(run(2, 0, true), (vec![ENTER, EXIT], crate::game::commands::SUCCESSFUL));
        assert_eq!(run(2, -1, false), (vec![ENTER], crate::game::commands::SUCCESSFUL));
        assert_eq!(run(-1, 0, true), (vec![ENTER], crate::game::commands::LOOPING));
    }

    /// 0x007A7068..0x007A7088: the pose ends looping for loops below 0, else plays Exit with play_exit, else succeeds.
    #[test]
    fn interact_with_object_pose_end_loops_exits_or_succeeds() {
        assert_eq!(run(-1, 1, true), (vec![ENTER, POSE], crate::game::commands::LOOPING));
        assert_eq!(
            run(1, 1, true),
            (vec![ENTER, POSE, EXIT], crate::game::commands::SUCCESSFUL)
        );
        assert_eq!(run(1, 1, false), (vec![ENTER, POSE], crate::game::commands::SUCCESSFUL));
    }

    /// 0x007A705A: Exit ending succeeds, and no phase past Exit is ever played.
    #[test]
    fn interact_with_object_exit_end_succeeds() {
        let (played, status) = run(3, 2, true);
        assert_eq!(status, crate::game::commands::SUCCESSFUL);
        assert_eq!(played.last(), Some(&EXIT));
        assert!(played.iter().all(|p| *p <= EXIT));
    }

    /// 0x007A70C0..0x007A70D0: the actor's side's cell; 0 fails with INVALID_DATA.
    #[test]
    fn interact_with_object_empty_cell_is_invalid_data() {
        assert_eq!(
            interact_with_object_clips(&Cells, true, true, POSE, 5, 2, 0)
                .unwrap()
                .row,
            22
        );
        assert_eq!(
            interact_with_object_clips(&Cells, true, true, POSE, 6, 2, 0),
            Err(crate::game::commands::INVALID_DATA)
        );
        assert_eq!(
            interact_with_object_clips(&Cells, false, true, POSE, 5, 3, 0),
            Err(crate::game::commands::INVALID_DATA)
        );
        assert_eq!(
            interact_with_object_clips(&Sides, true, true, EXIT, 5, 0, 0),
            Err(crate::game::commands::INVALID_DATA)
        );
    }

    /// 0x007A70DA..0x007A714A: a looping clip lasts its length times the loops, else its step length; negative is over.
    #[test]
    fn interact_with_object_phase_time() {
        assert_eq!(phase_seconds(true, 2.0, 0.5, 3), 6.0);
        assert_eq!(phase_seconds(false, 2.0, 0.5, 3), 0.5);
        assert_eq!(phase_seconds(true, 2.0, 0.5, -2), 0.0);
    }

    /// 0x007A7160..0x007A71AC: with a creature partner nothing plays where the actor already plays the row; with any other
    /// partner the actor plays whatever plays.
    #[test]
    fn interact_with_object_already_playing_only_matters_with_a_creature_partner() {
        let c = interact_with_object_clips(&Cells, true, true, ENTER, 5, 1, 10).unwrap();
        assert_eq!((c.row, c.own, c.partner), (10, None, None));
        let p = interact_with_object_clips(&Cells, false, true, ENTER, 5, 1, 10).unwrap();
        assert_eq!(p.own.map(|o| o.row), Some(10));
        assert_eq!(p.partner, None);
        let fresh = interact_with_object_clips(&Cells, true, true, ENTER, 5, 1, 99).unwrap();
        assert_eq!(fresh.own.map(|o| o.row), Some(10));
        assert!(fresh.partner.is_some());
    }

    /// 0x007A71DD..0x007A71F6: the actor's play is placed in Enter for the initiator side, the record's byte that side.
    #[test]
    fn interact_with_object_own_play_is_placed_in_enter_for_the_initiator() {
        let own = |creature, initiator, phase, pose| {
            interact_with_object_clips(&Cells, creature, initiator, phase, 5, pose, 0)
                .unwrap()
                .own
                .unwrap()
        };
        assert_eq!(
            own(true, true, ENTER, 1),
            PhaseClip {
                row: 10,
                placed: true,
                initiator: true
            }
        );
        assert_eq!(
            own(true, false, ENTER, 1),
            PhaseClip {
                row: 11,
                placed: false,
                initiator: false
            }
        );
        assert_eq!(
            own(true, true, POSE, 2),
            PhaseClip {
                row: 22,
                placed: false,
                initiator: true
            }
        );
        assert_eq!(
            own(true, true, EXIT, 1),
            PhaseClip {
                row: 40,
                placed: false,
                initiator: true
            }
        );
        // A placeable partner: the actor is the initiator side whatever its flag.
        assert_eq!(
            own(false, false, ENTER, 1),
            PhaseClip {
                row: 10,
                placed: true,
                initiator: true
            }
        );
        assert_eq!(
            own(false, false, EXIT, 1),
            PhaseClip {
                row: 40,
                placed: false,
                initiator: true
            }
        );
    }

    /// 0x007A7231..0x007A7261: a creature partner plays the other side's cell, placed in Enter for a non-initiator actor.
    #[test]
    fn interact_with_object_partner_plays_the_other_side() {
        let partner = |initiator, phase, pose| {
            interact_with_object_clips(&Cells, true, initiator, phase, 5, pose, 0)
                .unwrap()
                .partner
        };
        assert_eq!(
            partner(true, ENTER, 1),
            Some(PhaseClip {
                row: 11,
                placed: false,
                initiator: false
            })
        );
        assert_eq!(
            partner(false, ENTER, 1),
            Some(PhaseClip {
                row: 10,
                placed: true,
                initiator: true
            })
        );
        assert_eq!(
            partner(true, POSE, 2),
            Some(PhaseClip {
                row: 32,
                placed: false,
                initiator: false
            })
        );
        assert_eq!(
            partner(false, EXIT, 1),
            Some(PhaseClip {
                row: 40,
                placed: false,
                initiator: true
            })
        );
        // The other side's cell empty (PoseSync1): no partner play, the actor's still made.
        let c = interact_with_object_clips(&Cells, true, true, POSE, 5, 1, 0).unwrap();
        assert_eq!((c.own.map(|o| o.row), c.partner), (Some(21), None));
    }

    /// 0x007A6FF9: a step that plays a phase does not end the command.
    #[test]
    fn interact_with_object_a_play_goes_on() {
        let mut i = Interaction::default();
        for (finished, phase) in [(false, ENTER), (true, POSE), (true, EXIT)] {
            assert_eq!(i.step(1, 1, 1, true, finished), Step::Play(phase));
        }
        assert_eq!(
            i.step(1, 1, 1, true, true),
            Step::End(crate::game::commands::SUCCESSFUL)
        );
    }

    /// Fixture for `Commands::InteractStart` (0x00743690) through [`begin`]: table 123 row 1 places at Distance 2 with both
    /// angles 0, row 0 has a Percentage of 0; the creature's appearance (row 9) has a PerSpace of 0.5.
    struct StartRows;
    impl Data for StartRows {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, row, column) {
                (TABLE_SYNC_PLACEABLE, 1, "Percentage") => Some(0.5),
                (TABLE_SYNC_PLACEABLE, 1, "Distance") => Some(2.0),
                (TABLE_SYNC_PLACEABLE, 1, "AngleATK" | "AngleTarg") => Some(0.0),
                (TABLE_SYNC_PLACEABLE, 0, "Percentage") => Some(0.0),
                (TABLE_SYNC_PLACEABLE, 0, _) => Some(1.0),
                (crate::TABLE_APPEARANCE, 9, "PerSpace") => Some(0.5),
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// A world with the creature at `me` (appearance 9) and its partner of `kind` at the origin facing +y, and the interact
    /// command for interaction `id`, its skip flag `skip`.
    fn start(
        kind: crate::world::state::object::ObjectType,
        me: Vec3,
        id: i32,
        skip: bool,
    ) -> (Interacting, Option<Vec3>) {
        let mut w = crate::world::World::default();
        let creature = w.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            crate::scripting::value::OBJECT_INVALID,
            me,
        );
        let partner = w.add(kind, "p", "p", crate::scripting::value::OBJECT_INVALID, Vec3::ZERO);
        w.get_mut(creature).unwrap().appearance = 9;
        w.get_mut(partner).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
        let mut c = CommandData {
            kind: crate::game::commands::INTERACT,
            ints: vec![id],
            objects: vec![partner],
            flags: vec![false; 5],
            ..CommandData::default()
        };
        c.flags[FLAG_SKIP] = skip;
        begin(&w, Some(&StartRows), creature, &c).expect("the partner is there")
    }

    /// Flag 1 set: no sub-action 14 or 15, the command begins with sub-action 53 (0x007436E8 jumps to 0x00743915), however
    /// far the creature is from a placeable's usable spot.
    #[test]
    fn the_skip_flag_begins_the_animation_at_once() {
        let (st, goal) = start(
            crate::world::state::object::ObjectType::Placeable,
            Vec3::new(30.0, -40.0, 0.0),
            1,
            true,
        );
        assert_eq!((st.stage, st.turn, goal), (Stage::Playing, None, None));
        assert!(st.playing());
    }

    /// A placeable with a usable row, the creature beyond its PersonalSpace of the spot: sub-action 14 to the spot within
    /// 0.1 m (the float at 0x00AE7BD8), then 42 to the facing, on the ground.
    #[test]
    fn a_placeable_with_a_row_is_walked_to_its_spot_then_faced() {
        let (st, goal) = start(
            crate::world::state::object::ObjectType::Placeable,
            Vec3::new(5.0, 5.0, 0.0),
            1,
            false,
        );
        let (spot, facing) = compute_sync_placement(&row(2.0, 0.0, 0.0), Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
        assert!(near3(spot, Vec3::new(0.0, 2.0, 0.0)));
        assert_eq!((st.stage, goal, st.spot), (Stage::Walking, Some(spot), Some(spot)));
        assert_eq!(st.turn, Some(Turn::Facing(Vec3::new(facing.x, facing.y, 0.0))));
        assert_eq!(REPOSITION_RANGE, 0.1);
    }

    /// The spot is (0, 2, 0): the creature 0.5 from it on the ground (its PerSpace exactly) and 30 above takes no walk;
    /// 0.6 away it walks (FCOMP at 0x00743788, JP: PersonalSpace >= Distance2D skips).
    #[test]
    fn a_creature_within_its_personal_space_of_the_spot_is_not_moved() {
        let (st, goal) = start(
            crate::world::state::object::ObjectType::Placeable,
            Vec3::new(0.0, 2.5, 30.0),
            1,
            false,
        );
        assert_eq!((st.stage, st.turn, goal), (Stage::Playing, None, None));
        let (st, goal) = start(
            crate::world::state::object::ObjectType::Placeable,
            Vec3::new(0.0, 2.6, 0.0),
            1,
            false,
        );
        assert_eq!(st.stage, Stage::Walking);
        assert!(goal.is_some());
    }

    /// A creature partner is no placeable (GetPlaceableById 0x005D5B40 gives none): sub-action 15 to it, then 39 to it,
    /// though its row of table 123 places.
    #[test]
    fn a_creature_partner_is_approached_then_turned_to() {
        let (st, goal) = start(
            crate::world::state::object::ObjectType::Creature,
            Vec3::new(5.0, 5.0, 0.0),
            1,
            false,
        );
        assert_eq!(
            (st.stage, st.turn, goal),
            (Stage::Walking, Some(Turn::Partner), Some(Vec3::ZERO))
        );
    }

    /// A placeable whose row does not place (Percentage 0, or no row): ComputeSyncPlacement answers false (0x00743756) and
    /// the creature approaches it as it would a creature.
    #[test]
    fn a_placeable_without_a_placing_row_is_approached() {
        for id in [0, 7] {
            let (st, goal) = start(
                crate::world::state::object::ObjectType::Placeable,
                Vec3::new(5.0, 5.0, 0.0),
                id,
                false,
            );
            assert_eq!(
                (st.stage, st.turn, goal),
                (Stage::Walking, Some(Turn::Partner), Some(Vec3::ZERO))
            );
        }
    }

    #[test]
    fn a_creature_partner_is_given_the_rows_of_the_other_side() {
        use crate::world::World;
        use crate::world::state::object::ObjectType;
        /// Fixture: the Sync family's Enter row of the test's table.
        const ENTER_SYNC: i32 = 701;
        /// Fixture: the Sync family's Exit row of the test's table.
        const EXIT_SYNC: i32 = 703;
        /// Fixture: the interaction's row in the test's table.
        const ROW: i32 = 5;
        struct Rows;
        impl Data for Rows {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                match (table, column, row) {
                    (124, "Enter", 5) => Some(700),
                    (TABLE_SYNC_CREATURE, "EnterSync", ROW) => Some(ENTER_SYNC),
                    (124, "Exit", 5) => Some(702),
                    (TABLE_SYNC_CREATURE, "ExitSync", ROW) => Some(EXIT_SYNC),
                    _ => None,
                }
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let mut w = World::default();
        let actor = w.add(
            ObjectType::Creature,
            "a",
            "a",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        let partner = w.add(
            ObjectType::Creature,
            "p",
            "p",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::new(1.0, 1.0, 1.0),
        );
        // The partner has no command of its own; the actor, the initiator, interacts with it (id 5).
        let mut c = CommandData {
            kind: crate::game::commands::INTERACT,
            ints: vec![5],
            objects: vec![partner],
            ..Default::default()
        };
        c.flags = vec![false, false, true];
        w.get_mut(actor).unwrap().commands.push_back(c);
        // The initiator takes the plain family (Enter, Exit); its partner is owed the Sync family.
        assert_eq!(
            partner_rows(&w, actor, &Rows),
            Some((partner, vec![ENTER_SYNC, EXIT_SYNC]))
        );
        // The partner's own step readies nothing: the rows are the actor's step's.
        assert_eq!(partner_rows(&w, partner, &Rows), None);
        // A partner that is no creature, or the actor itself, is owed none.
        w.get_mut(actor).unwrap().commands[0].objects = vec![actor];
        assert_eq!(partner_rows(&w, actor, &Rows), None);
    }

    /// The statuses an interact command can end with: a success, a failure, a clear.
    const END_STATUSES: [i32; 3] = [
        crate::game::commands::SUCCESSFUL,
        crate::game::combat::attack::FAILED,
        crate::game::commands::CLEARED,
    ];

    /// An interact command with `partner` as its object 0.
    fn interact_command(partner: u32) -> CommandData {
        CommandData {
            kind: crate::game::commands::INTERACT,
            objects: vec![partner],
            ..CommandData::default()
        }
    }

    /// 0x00747309: a creature's interact end, whatever its status, sets its interaction count to exactly 1
    /// (`SetControllerInteractionCount(1)` 0x0069EBB0), from 0 (the animation's) as from 1 (never begun) or 2.
    #[test]
    fn interact_end_0x007472e0_sets_the_interaction_count_to_one() {
        use crate::ai::movement::{INTERACTION_COUNT, set_controller_interaction_count};
        for status in END_STATUSES {
            for before in [0, 1, 2] {
                let (mut w, area) = crate::test_support::world();
                let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
                let p = crate::test_support::creature(&mut w, area, 1, Vec3::X);
                set_controller_interaction_count(&mut w, c, before);
                w.command_ended(c, &interact_command(p), status, false);
                assert_eq!(
                    w.get(c).unwrap().state.get(INTERACTION_COUNT),
                    Some(&1),
                    "status {status}, before {before}"
                );
            }
        }
    }

    /// 0x00747318: the creature's slot +0x178 (`EndManualPlacement` 0x006BA870) clears a manual placement set and asks for the
    /// creature's snap to the ground, whatever the status; with none set nothing is snapped.
    #[test]
    fn interact_end_0x007472e0_ends_the_manual_placement_with_a_snap() {
        use crate::ai::movement::MANUAL_PLACEMENT;
        for status in END_STATUSES {
            let (mut w, area) = crate::test_support::world();
            let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
            let p = crate::test_support::creature(&mut w, area, 1, Vec3::X);
            w.get_mut(c).unwrap().state.insert(MANUAL_PLACEMENT, 1);
            w.command_ended(c, &interact_command(p), status, false);
            assert!(
                !w.get(c).unwrap().state.contains_key(MANUAL_PLACEMENT),
                "status {status}"
            );
            assert_eq!(w.placement_snaps, [c], "status {status}");

            let (mut w, area) = crate::test_support::world();
            let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
            let p = crate::test_support::creature(&mut w, area, 1, Vec3::X);
            w.command_ended(c, &interact_command(p), status, false);
            assert!(w.placement_snaps.is_empty(), "status {status}");
        }
    }

    /// 0x00747303: an object that is no creature (slot +0x10 null) keeps its interaction count and manual placement; the
    /// shared end (`EndShared` 0x00746900 at 0x0074731F) still sends its COMMAND_COMPLETE.
    #[test]
    fn interact_end_0x007472e0_leaves_a_non_creature_but_still_ends_shared() {
        use crate::ai::movement::{INTERACTION_COUNT, MANUAL_PLACEMENT};
        let (mut w, area) = crate::test_support::world();
        let o = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            Vec3::ZERO,
        );
        let p = crate::test_support::creature(&mut w, area, 0, Vec3::X);
        w.get_mut(o).unwrap().state.insert(MANUAL_PLACEMENT, 1);
        w.command_ended(o, &interact_command(p), crate::game::combat::attack::FAILED, true);
        let s = &w.get(o).unwrap().state;
        assert!(!s.contains_key(INTERACTION_COUNT));
        assert_eq!(s.get(MANUAL_PLACEMENT), Some(&1));
        assert!(w.placement_snaps.is_empty());
        assert!(w.has_queued(crate::game::commands::COMMAND_COMPLETE));
    }

    /// 0x0074731F: the shared end (`EndShared` 0x00746900) runs after the handler's own work for a creature too, whatever the
    /// status: the command kept as the previous one and its COMMAND_COMPLETE sent.
    #[test]
    fn interact_end_0x007472e0_chains_to_the_shared_end_for_a_creature() {
        for status in END_STATUSES {
            let (mut w, area) = crate::test_support::world();
            let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
            let p = crate::test_support::creature(&mut w, area, 1, Vec3::X);
            assert!(!w.has_queued(crate::game::commands::COMMAND_COMPLETE));
            w.command_ended(c, &interact_command(p), status, false);
            let previous = w.get(c).unwrap().previous.as_ref().map(|d| (d.kind, d.objects.clone()));
            assert_eq!(
                previous,
                Some((crate::game::commands::INTERACT, vec![p])),
                "status {status}"
            );
            assert!(w.has_queued(crate::game::commands::COMMAND_COMPLETE), "status {status}");
        }
    }

    /// What sub-action 53's first run takes (0x007A7130: the interaction count 0; 0x007A7139: +0x420 set) the end handler
    /// gives back (0x00747309, 0x00747318): the count 1 again, the manual placement cleared with one snap asked.
    #[test]
    fn interact_end_0x007472e0_gives_back_what_sub_action_53_took() {
        use crate::ai::movement::{INTERACTION_COUNT, MANUAL_PLACEMENT};
        for status in END_STATUSES {
            let (mut w, area) = crate::test_support::world();
            let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
            let p = crate::test_support::creature(&mut w, area, 1, Vec3::X);
            controller_off(&mut w, c);
            let s = &w.get(c).unwrap().state;
            assert_eq!(s.get(INTERACTION_COUNT), Some(&0));
            assert_eq!(s.get(MANUAL_PLACEMENT), Some(&1));
            assert!(w.placement_snaps.is_empty(), "no snap while the animation plays");
            w.command_ended(c, &interact_command(p), status, false);
            let s = &w.get(c).unwrap().state;
            assert_eq!(s.get(INTERACTION_COUNT), Some(&1), "status {status}");
            assert!(!s.contains_key(MANUAL_PLACEMENT), "status {status}");
            assert_eq!(w.placement_snaps, [c], "status {status}");
        }
    }
}

#[cfg(test)]
mod turned_tests {
    use super::*;

    /// `RotateVector` of `FromYawPitchRoll` (0x004EE200): +x a quarter turn about z is +y, z kept.
    #[test]
    fn a_vector_is_turned_counter_clockwise_by_degrees() {
        let from = Vec3::new(1.0, 0.0, 0.5);
        let v = turned(from, 90.0);
        assert!((v - Vec3::new(0.0, 1.0, 0.5)).length() < 1e-5, "{v:?}");
        assert_eq!(v, Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0).rotate(from));
    }
}
