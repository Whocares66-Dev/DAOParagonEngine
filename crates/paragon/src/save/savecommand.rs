//! The commands and tactics of a save and of the script world (issue #20): a save keeps a command as the exe's
//! parameter block (`CDataArrays`: ints, floats, flags, objects, strings and vectors by index; DAOLib
//! dev/script_commands/commands.md), the script world keeps it as its constructors make it (`CommandData`), which
//! differs for a few kinds (a wait's milliseconds are seconds here, a turn's direction a facing, a location a place
//! and a facing). Both ways are here, so a save of the original restores and a save of Paragon's own writes back
//! what it read.
//!
//! What a load does with them (DAOLib dev/SAVES.md): the common object read (0x00698ED0) restores an object's
//! commands and action queue only on a saved game's load, not when an area comes back from the kept list. The restore
//! (0x00744DF0, 0x00747100) puts the queue back in order and the command under way as the current one with its
//! sub-actions raw, its start handler not called: it resumes (SAVES.md :92), and is never in the queue (:98).

use bevy::prelude::*;
use daolib_sys::save::{DataArrays, SavedCommand, SavedSubaction, SavedTacticEntry, SavedTactics};
use paragon_core::{
    ATTACK, CommandData, FLY, JUMP_TO_LOCATION, Location, MOVE_TO_LOCATION, MOVE_TO_POINTS, OBJECT_INVALID,
    PLAY_ANIMATION, SUBACTION_MOVE_POINTS, Subaction, TURN, Tactic, TacticsData, USE_ABILITY, WAIT, World,
};

/// SavegameTacticEntryTargetObjectID and ConditionObjectID where the row names no object: 0. The row's constructor
/// (0x007AD310) zeroes both and only the GUI sets them (DAOLib dev/PARTY.md), and the rows of the original's saves hold 0.
/// A 0xFFFFFFFF, which an earlier Paragon wrote, reads as none too.
const NO_OBJECT: u32 = 0;

/// A SCRIPT facing in degrees as an orientation vector (DAOLib dev/script_commands/locations.md): 0 is -y. A location's
/// facing here is the engine angle, so it goes through `paragon_core::mirror_facing` on the way.
fn direction(facing: f32) -> [f32; 3] {
    let a = facing.to_radians();
    [-a.sin(), -a.cos(), 0.0]
}

/// The facing of an orientation vector: atan2(-x, -y) in degrees, a zero vector as (1, 0, 0).
fn facing_of_direction(v: [f32; 3]) -> f32 {
    let (x, y) = if v[0] * v[0] + v[1] * v[1] <= 1e-6 {
        (1.0, 0.0)
    } else {
        (v[0], v[1])
    };
    (-x).atan2(-y).to_degrees()
}

/// A command of a save as the script world keeps it. `area` is the owner's, and `facing` its own: the exe's
/// command keeps no area, and a move that saved no orientation does not turn.
pub fn command_from_saved(c: &SavedCommand, area: u32, facing: f32) -> CommandData {
    let d = &c.data;
    let int = |i: usize| d.ints.get(i).copied().unwrap_or(0);
    let flag = |i: usize| d.bools.get(i).is_some_and(|b| *b != 0);
    let at = |position: [f32; 3], toward: Option<&[f32; 3]>| Location {
        area,
        position,
        facing: toward.map_or(facing, |v| paragon_core::mirror_facing(facing_of_direction(*v))),
        orientation: toward.is_none_or(|v| v[0] == 0.0 && v[1] == 0.0).then_some([0.0; 3]),
    };
    let mut out = CommandData {
        kind: i32::from(c.kind),
        ints: d.ints.clone(),
        floats: d.floats.clone(),
        objects: d.objects.clone(),
        strings: d.strings.clone(),
        flags: d.bools.iter().map(|b| *b != 0).collect(),
        is_static: c.is_static,
        // The record's player-issued word, field 0x4156 where the save has it (ReadFromSave 0x00744DF0, read at 0x00744E6C).
        player_issued: c.player_issued,
        ..CommandData::default()
    };
    match out.kind {
        // Int 0 the milliseconds (CommandWait, 0x0066FDB0).
        WAIT => {
            out.ints.clear();
            out.floats = vec![int(0).max(0) as f32 / 1000.0];
        }
        // Int 0 the animation, int 2 the loops, int 7 the blend (2: none), flag 4 play next (0x0066FC20); as
        // the script's arguments, in their order.
        PLAY_ANIMATION => {
            out.ints = vec![int(0), int(2), i32::from(flag(4)), i32::from(int(7) != 2)];
            out.floats.clear();
        }
        // Vector 0 the direction (0x0066E9D0).
        TURN => {
            out.floats = d
                .vectors
                .first()
                .map_or_else(Vec::new, |v| vec![facing_of_direction(*v)]);
        }
        // Int 2 the forced result, object 0 the target (0x0066E710).
        ATTACK => out.ints = vec![int(2)],
        // Int 0 the ability, object 0 the target, vector 0 the point, float 0 the conjure time, string 0 the item.
        USE_ABILITY => {
            out.ints = vec![int(0)];
            out.floats = vec![d.floats.first().copied().unwrap_or(-1.0)];
            out.location = d.vectors.first().map(|p| at(*p, None));
            out.objects.truncate(1);
        }
        // Vector 0 the position and vector 1 the orientation, flag 1 the run (0x0066F080); the run is also int 0
        // for the host.
        MOVE_TO_LOCATION => {
            out.ints = vec![i32::from(flag(1))];
            out.location = d.vectors.first().map(|p| at(*p, d.vectors.get(1)));
        }
        FLY => out.location = d.vectors.first().map(|p| at(*p, d.vectors.get(1))),
        // The same, and object 0 the location's area (0x00670010).
        JUMP_TO_LOCATION => {
            let area = out.objects.first().copied().unwrap_or(area);
            out.objects.clear();
            out.location = d.vectors.first().map(|p| Location {
                area,
                ..at(*p, d.vectors.get(1))
            });
        }
        // Vector 5 + i the places' positions alone (0x00673280).
        MOVE_TO_POINTS => {
            out.locations = d
                .vectors
                .iter()
                .skip(5)
                .map(|p| Location {
                    area,
                    position: *p,
                    facing: 0.0,
                    orientation: None,
                })
                .collect();
        }
        _ => {}
    }
    out
}

/// A command of the script world as a save keeps it: the exe's layout, which `command_from_saved` reads back.
pub fn saved_from_command(c: &CommandData) -> SavedCommand {
    let mut d = DataArrays {
        ints: c.ints.clone(),
        floats: c.floats.clone(),
        bools: c.flags.iter().map(|b| i32::from(*b)).collect(),
        objects: c.objects.clone(),
        strings: c.strings.clone(),
        ..DataArrays::default()
    };
    let int = |i: usize| c.ints.get(i).copied().unwrap_or(0);
    let float = |i: usize| c.floats.get(i).copied().unwrap_or(0.0);
    let place = |l: &Location| {
        let toward = l
            .turn()
            .is_some()
            .then(|| direction(paragon_core::mirror_facing(l.facing)));
        std::iter::once(l.position).chain(toward)
    };
    match c.kind {
        WAIT => {
            d.ints = vec![(float(0).max(0.0) * 1000.0).round() as i32];
            d.floats.clear();
        }
        PLAY_ANIMATION => {
            d.ints = vec![
                int(0),
                0,
                int(1),
                0,
                0,
                0,
                0,
                if c.ints.len() > 3 && int(3) == 0 { 2 } else { 0 },
            ];
            d.bools = vec![0, 0, 0, 0, i32::from(int(2) != 0)];
            d.floats.clear();
        }
        TURN => {
            d.vectors = c.floats.first().map(|f| direction(*f)).into_iter().collect();
            d.floats.clear();
        }
        ATTACK => d.ints = vec![0, 0, int(0)],
        USE_ABILITY => {
            d.ints = vec![int(0)];
            d.vectors = vec![c.location.map_or([0.0; 3], |l| l.position)];
            d.floats = vec![c.floats.first().copied().unwrap_or(-1.0)];
            d.objects = vec![c.objects.first().copied().unwrap_or(OBJECT_INVALID), OBJECT_INVALID];
        }
        MOVE_TO_LOCATION | FLY | JUMP_TO_LOCATION => {
            d.ints.clear();
            d.vectors = c.location.iter().flat_map(place).collect();
            if c.kind == JUMP_TO_LOCATION {
                d.objects = c.location.iter().map(|l| l.area).collect();
            }
        }
        MOVE_TO_POINTS => {
            d.vectors = vec![[0.0; 3]; 5];
            d.vectors.extend(c.locations.iter().map(|l| l.position));
        }
        _ => {}
    }
    SavedCommand {
        kind: c.kind as u8,
        is_static: c.is_static,
        player_issued: c.player_issued,
        data: d,
    }
}

pub(crate) fn subaction_from_saved(s: &SavedSubaction) -> Subaction {
    Subaction {
        kind: s.kind,
        flag: s.flag,
        interruptable: s.interruptable,
        elapsed_ms: s.elapsed_ms,
        last_ms: s.last_ms,
        length_ms: s.length_ms,
        delay_ms: s.delay_ms,
        ints: s.data.ints.clone(),
        flags: s.data.bools.iter().map(|b| *b != 0).collect(),
        floats: s.data.floats.clone(),
        objects: s.data.objects.clone(),
        strings: s.data.strings.clone(),
        vectors: s.data.vectors.clone(),
        quaternions: s.data.quaternions.clone(),
    }
}

/// An object's saved commands put back (a saved game's load): the queue in order, and the command under way as the
/// current one with its saved sub-actions (`subactions` none where the save has no list: it stays current with an empty
/// list, which its first step ends, as 0x00747199 reads the two apart). The restore itself is the engine's (0x00744DF0,
/// 0x00747100; DAOLib dev/SAVES.md :92).
pub fn restore_commands(
    world: &mut World,
    object: u32,
    current: Option<&SavedCommand>,
    queued: &[SavedCommand],
    subactions: Option<&[SavedSubaction]>,
) {
    let Some(o) = world.get(object) else { return };
    let (area, facing) = (o.area, o.facing());
    if current.is_none() && queued.is_empty() {
        return;
    }
    world.restore_commands(
        object,
        current.map(|c| command_from_saved(c, area, facing)),
        queued.iter().map(|c| command_from_saved(c, area, facing)).collect(),
        subactions.map(|l| l.iter().map(subaction_from_saved).collect()),
    );
}

/// The sub-actions of an object's command under way, as the host can say them now (`scripting::commands::live_of`).
pub type Live<'a> = &'a dyn Fn(u32, &CommandData) -> Option<Vec<Subaction>>;

/// An object's commands as a save keeps them: its queue, the command under way and that command's sub-actions
/// (`SubAction::Write` 0x00743C70). The sub-actions are an empty list for a command all done (it ends with success on a
/// load), those the host gives for a wait or an animation (`live`), or a load's not yet taken up (`Object::resumed`). A
/// command under way with none of these is put at the front of the queue and none is under way: it begins again on a
/// load, and a `.das` is not told that a command with an empty sub-action list is done.
pub fn commands_of(
    world: &World,
    object: u32,
    live: Live<'_>,
) -> (Vec<SavedCommand>, Option<SavedCommand>, Option<Vec<SavedSubaction>>) {
    let Some(o) = world.get(object) else {
        return (Vec::new(), None, None);
    };
    let mut queue: Vec<SavedCommand> = o.commands.iter().map(saved_from_command).collect();
    let Some(current) = o.current.as_ref() else {
        return (queue, None, None);
    };
    let subs = if world.finished(object) {
        Some(Vec::new())
    } else {
        live(object, current).or_else(|| o.resumed.clone())
    };
    match subs {
        Some(list) => (
            queue,
            Some(saved_from_command(current)),
            Some(list.iter().map(subaction_to_saved).collect()),
        ),
        None => {
            queue.insert(0, saved_from_command(current));
            (queue, None, None)
        }
    }
}

/// The types whose flag 0 `SubAction::Write` (0x00743C70) writes cleared (0x00743C9F..0x00743CB9: `iVar1 == 0xE, 0xF, 4 or 0x34`,
/// then `SetFlag(0, 0)` before `WriteToSave` and the old value put back after, 0x00743D6A): a move to an object (4), the
/// animation (14, 15) and the move through places (52, [`SUBACTION_MOVE_POINTS`]) are set up again on a load.
const FLAG_0_CLEARED_ON_SAVE: [u32; 4] = [0xE, 0xF, 4, SUBACTION_MOVE_POINTS];

fn subaction_to_saved(s: &Subaction) -> SavedSubaction {
    let mut bools: Vec<i32> = s.flags.iter().map(|b| i32::from(*b)).collect();
    if FLAG_0_CLEARED_ON_SAVE.contains(&s.kind) {
        // `CDataArrays::SetFlag(0, 0)`: the array reaches flag 0 if it did not, as every setter of the arrays does.
        match bools.first_mut() {
            Some(flag) => *flag = 0,
            None => bools.push(0),
        }
    }
    SavedSubaction {
        kind: s.kind,
        flag: s.flag,
        interruptable: s.interruptable,
        elapsed_ms: s.elapsed_ms,
        last_ms: s.last_ms,
        length_ms: s.length_ms,
        delay_ms: s.delay_ms,
        data: DataArrays {
            ints: s.ints.clone(),
            bools,
            floats: s.floats.clone(),
            objects: s.objects.clone(),
            strings: s.strings.clone(),
            vectors: s.vectors.clone(),
            quaternions: s.quaternions.clone(),
        },
    }
}

/// A row as `PartyTacticEntry::ReadFromSave` (0x007ADD20) reads it: Enabled 0x41B9, Target 0x41BA, Condition 0x41BB, Command
/// 0x41BC, CommandParam 0x41BD, the item's tag and resref 0x41C5 and 0x41C6 (only where the struct has 0x41C5), the target
/// and condition objects 0x41B2 and 0x41B3 (-1 where absent); DAOLib's reader gives the fields, this makes the row.
fn tactic_from_saved(e: &SavedTacticEntry) -> Tactic {
    let object = |id: u32| (id != NO_OBJECT && id != u32::MAX).then_some(id);
    Tactic {
        enabled: e.enabled,
        target_type: i32::from(e.target),
        condition: i32::from(e.condition),
        command: e.command,
        param: e.command_param,
        target_object: object(e.target_object),
        condition_object: object(e.condition_object),
        // CommandItem (+0xC8) is not in PTE1: a loaded row has none (the ctor's -1) until the screen picks one.
        command_item: paragon_core::OBJECT_INVALID,
        item_tag: e.item_tag.clone(),
        item_resref: e.item_resref.clone(),
    }
}

fn saved_from_tactic(t: &Tactic) -> SavedTacticEntry {
    SavedTacticEntry {
        target_object: t.target_object.unwrap_or(NO_OBJECT),
        condition_object: t.condition_object.unwrap_or(NO_OBJECT),
        enabled: t.enabled,
        target: t.target_type as u8,
        condition: t.condition as u16,
        command: t.command,
        command_param: t.param,
        item_tag: t.item_tag.clone(),
        item_resref: t.item_resref.clone(),
    }
}

/// A party member's saved tactics put back, if it has a tactics object (it is in the pool).
pub fn restore_tactics(world: &mut World, object: u32, saved: &SavedTactics) {
    let data = TacticsData {
        enabled: saved.enabled,
        dirty: saved.dirty,
        preset_type: saved.preset_type,
        preset_index: saved.preset_index,
        entries: saved.entries.iter().map(tactic_from_saved).collect(),
        presets: saved.preset_list.iter().map(|p| i32::from(*p)).collect(),
        custom: saved
            .custom
            .iter()
            .map(|l| l.iter().map(tactic_from_saved).collect())
            .collect(),
    };
    if !paragon_core::restore_tactics(world, object, data) {
        debug!("load: {object} has saved tactics but is not in the pool");
    }
}

/// A party member's tactics as a save keeps them; none for a creature that has no tactics object.
pub fn tactics_of(world: &World, object: u32) -> Option<SavedTactics> {
    let t = paragon_core::tactics_of(world, object)?;
    Some(SavedTactics {
        enabled: t.enabled,
        dirty: t.dirty,
        preset_type: t.preset_type,
        preset_index: t.preset_index,
        entries: t.entries.iter().map(saved_from_tactic).collect(),
        preset_list: t.presets.iter().map(|p| *p as u8).collect(),
        custom: t
            .custom
            .iter()
            .map(|l| l.iter().map(saved_from_tactic).collect())
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::{MOVE_TO_OBJECT, SHEATHING, START_CONVERSATION, USE_OBJECT};

    const AREA: u32 = 77;
    const FACING: f32 = 33.0;

    /// A command of the script world written and read back is itself (the area and ids aside).
    fn round_trip(c: CommandData) -> CommandData {
        command_from_saved(&saved_from_command(&c), AREA, FACING)
    }

    fn at(position: [f32; 3], facing: f32) -> Location {
        Location {
            area: AREA,
            position,
            facing,
            orientation: None,
        }
    }

    /// `Command::ReadFromSave` (0x00744DF0) reads the player-issued word (field 0x4156, at 0x00744E6C) back into the
    /// command's +0x10, so a player's order saved is the player's after the load (`GetCommandIsPlayerIssued` 1); it is no
    /// data flag.
    #[test]
    fn read_from_save_0x00744df0_keeps_the_player_issued_word() {
        let order = CommandData {
            kind: WAIT,
            floats: vec![1.0],
            player_issued: true,
            ..CommandData::default()
        };
        let saved = saved_from_command(&order);
        assert!(saved.player_issued);
        assert!(saved.data.bools.is_empty(), "no data flag carries it");
        assert!(round_trip(order).player_issued);
    }

    #[test]
    fn a_wait_is_the_exes_milliseconds_in_a_save() {
        let wait = CommandData {
            kind: WAIT,
            floats: vec![1.5],
            ..CommandData::default()
        };
        let saved = saved_from_command(&wait);
        assert_eq!(saved.data.ints, [1500]);
        assert!(saved.data.floats.is_empty());
        assert_eq!(round_trip(wait.clone()), wait);
        // A save of the original: Wait with int 0 = 1000 (a hero's, in every save seen).
        let original = SavedCommand {
            kind: 13,
            data: DataArrays {
                ints: vec![1000],
                ..DataArrays::default()
            },
            ..SavedCommand::default()
        };
        assert_eq!(command_from_saved(&original, AREA, FACING).floats, [1.0]);
    }

    /// `SubAction::Write` (0x00743C70): a move, an animation or a move through places is saved with its flag 0 (set up) clear, the
    /// live sub-action keeping it; any other type is saved as it is.
    #[test]
    fn subaction_write_0x00743c70_clears_flag_0_of_the_four_types() {
        for kind in [4, 14, 15, 52] {
            let s = Subaction {
                kind,
                flags: vec![true, true],
                ..Subaction::default()
            };
            assert_eq!(subaction_to_saved(&s).data.bools, [0, 1], "type {kind}");
            assert_eq!(s.flags, [true, true], "the live flag stays");
        }
        let wait = Subaction {
            kind: 36,
            flags: vec![true],
            ..Subaction::default()
        };
        assert_eq!(subaction_to_saved(&wait).data.bools, [1]);
    }

    #[test]
    fn an_animation_is_read_from_the_exes_ints_and_flag() {
        // A creature of a real save plays animation 800, 15 loops, play next off, blend on.
        let original = SavedCommand {
            kind: 14,
            data: DataArrays {
                ints: vec![800, 0, 15, 0, 0, 0, 0, 0],
                bools: vec![0, 0, 0, 0, 1],
                ..DataArrays::default()
            },
            ..SavedCommand::default()
        };
        let c = command_from_saved(&original, AREA, FACING);
        assert_eq!(c.ints, [800, 15, 1, 1]);
        let played = CommandData {
            kind: PLAY_ANIMATION,
            ints: vec![640, -1, 0, 0],
            ..CommandData::default()
        };
        let saved = saved_from_command(&played);
        assert_eq!(
            (saved.data.ints[0], saved.data.ints[2], saved.data.ints[7]),
            (640, -1, 2)
        );
        assert_eq!(round_trip(played.clone()).ints, played.ints);
    }

    #[test]
    fn moves_and_jumps_keep_their_places() {
        let flags = |run: bool| {
            let mut f = vec![false; 11];
            f[1] = run;
            f[10] = true;
            f
        };
        let go = CommandData {
            kind: MOVE_TO_LOCATION,
            ints: vec![1],
            flags: flags(true),
            location: Some(at([1.0, 2.0, 3.0], 90.0)),
            ..CommandData::default()
        };
        let back = round_trip(go.clone());
        assert_eq!(
            (back.ints.clone(), back.flags.clone()),
            (go.ints.clone(), go.flags.clone())
        );
        let l = back.location.expect("a place");
        assert_eq!((l.area, l.position), (AREA, [1.0, 2.0, 3.0]));
        assert!((l.facing - 90.0).abs() < 1e-3);
        let jump = CommandData {
            kind: JUMP_TO_LOCATION,
            location: Some(at([4.0, 5.0, 6.0], -45.0)),
            ..CommandData::default()
        };
        let saved = saved_from_command(&jump);
        assert_eq!(saved.data.objects, [AREA], "a jump's area is its object 0 (0x00670010)");
        let back = round_trip(jump);
        assert!(back.objects.is_empty());
        assert_eq!(back.location.map(|l| l.area), Some(AREA));
        let points = CommandData {
            kind: MOVE_TO_POINTS,
            ints: vec![0, 0, 0, 0, 2, 0, 0],
            locations: vec![at([1.0, 1.0, 0.0], 0.0), at([2.0, 2.0, 0.0], 0.0)],
            flags: vec![false; 16],
            ..CommandData::default()
        };
        assert_eq!(saved_from_command(&points).data.vectors.len(), 7);
        assert_eq!(round_trip(points.clone()).locations, points.locations);
    }

    #[test]
    fn a_move_with_no_saved_orientation_keeps_the_creatures_facing() {
        // Real saves: a party member's move to a location has vector 0 alone.
        let original = SavedCommand {
            kind: 20,
            data: DataArrays {
                ints: vec![0],
                floats: vec![1e-6],
                bools: vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
                vectors: vec![[16.25, 233.3, 31.0]],
                ..DataArrays::default()
            },
            ..SavedCommand::default()
        };
        let c = command_from_saved(&original, AREA, FACING);
        assert_eq!(c.location, Some(at([16.25, 233.3, 31.0], FACING).unoriented()));
        assert_eq!(c.location.and_then(|l| l.turn()), None);
        assert_eq!(saved_from_command(&c).data.vectors, vec![[16.25, 233.3, 31.0]]);
        assert!(c.flag(paragon_core::FLAG_RUN));
        assert!(c.flag(12));
    }

    #[test]
    fn the_other_constructors_come_back_as_they_went() {
        for c in [
            CommandData {
                kind: TURN,
                floats: vec![120.0],
                ..CommandData::default()
            },
            CommandData {
                kind: ATTACK,
                ints: vec![2],
                objects: vec![9],
                ..CommandData::default()
            },
            CommandData {
                kind: USE_ABILITY,
                ints: vec![30001],
                floats: vec![-1.0],
                location: Some(at([1.0, 2.0, 3.0], FACING)),
                objects: vec![5],
                strings: vec!["tag".into()],
                ..CommandData::default()
            },
            CommandData {
                kind: MOVE_TO_OBJECT,
                floats: vec![2.0, 1.0],
                objects: vec![4],
                flags: vec![false, true, false, false, false, true],
                ..CommandData::default()
            },
            CommandData {
                kind: USE_OBJECT,
                ints: vec![3],
                objects: vec![4],
                ..CommandData::default()
            },
            CommandData {
                kind: START_CONVERSATION,
                objects: vec![4],
                strings: vec!["dlg".into()],
                ..CommandData::default()
            },
            CommandData {
                kind: SHEATHING,
                ints: vec![1, 1500],
                ..CommandData::default()
            },
            CommandData {
                kind: FLY,
                flags: vec![false],
                is_static: true,
                location: Some(at([1.0, 0.0, 0.0], 10.0)),
                ..CommandData::default()
            },
        ] {
            let back = round_trip(c.clone());
            assert_eq!(back.kind, c.kind);
            assert_eq!(
                (&back.ints, &back.objects, &back.strings),
                (&c.ints, &c.objects, &c.strings)
            );
            assert_eq!((back.is_static, &back.flags), (c.is_static, &c.flags));
            assert_eq!(back.floats.len(), c.floats.len());
            for (a, b) in back.floats.iter().zip(&c.floats) {
                assert!((a - b).abs() < 1e-3, "{:?} and {:?}", back.floats, c.floats);
            }
        }
    }

    /// The command under way stays under way and the queue behind it, and the saved ids are not kept. A save with no
    /// sub-action list for it (this one) gives it the empty list the object starts with (0x00747199 reads the command and its
    /// list apart, `CommandQueue::Restore` 0x00747100), so its first step ends it.
    #[test]
    fn a_load_restores_the_command_under_way_and_the_queue() {
        let mut world = World::default();
        let hero = world.hero();
        let wait = |ms: i32| SavedCommand {
            kind: 13,
            data: DataArrays {
                ints: vec![ms],
                ..DataArrays::default()
            },
            ..SavedCommand::default()
        };
        /// Fixture: the current command's wait, in the save's milliseconds.
        const CURRENT_MS: i32 = 500;
        /// Fixture: the queue's waits.
        const QUEUED_MS: [i32; 2] = [1000, 2000];
        let seconds = |ms: i32| ms as f32 / paragon_core::ai_slice::MS_PER_SECOND;
        restore_commands(&mut world, hero, Some(&wait(CURRENT_MS)), &QUEUED_MS.map(wait), None);
        let o = world.get(hero).unwrap();
        assert_eq!(o.current.as_ref().map(|c| c.floats[0]), Some(seconds(CURRENT_MS)));
        assert_eq!(
            o.commands.iter().map(|c| c.floats[0]).collect::<Vec<_>>(),
            QUEUED_MS.map(seconds)
        );
        let ids: Vec<u64> = o.current.iter().chain(&o.commands).map(|c| c.id).collect();
        assert!(ids.iter().all(|i| *i != 0) && ids[0] != ids[1] && ids[1] != ids[2]);
        // And back out: the command under way with its empty list (done), the queue behind it.
        let (queued, current, subs) = commands_of(&world, hero, &|_, _| None);
        assert_eq!(queued.len(), QUEUED_MS.len());
        assert_eq!(current.map(|c| c.data.ints), Some(vec![CURRENT_MS]));
        assert_eq!(subs.map(|l| l.len()), Some(0));
    }

    /// A row with no object is saved with 0, as the original's rows are; an older Paragon save's 0xFFFFFFFF reads as none.
    #[test]
    fn a_tactic_row_without_an_object_is_saved_as_0() {
        let row = tactic_from_saved(&SavedTacticEntry {
            target_object: u32::MAX,
            condition_object: 0,
            ..SavedTacticEntry::default()
        });
        assert_eq!((row.target_object, row.condition_object), (None, None));
        let saved = saved_from_tactic(&row);
        assert_eq!((saved.target_object, saved.condition_object), (0, 0));
    }

    #[test]
    fn tactics_round_trip_through_the_pool() {
        let mut world = World::default();
        let hero = world.hero();
        let entry = |command| SavedTacticEntry {
            target_object: NO_OBJECT,
            condition_object: 12,
            enabled: true,
            target: 2,
            condition: 3,
            command,
            command_param: 7,
            item_tag: "potion".into(),
            item_resref: "gen_im_potion".into(),
        };
        let saved = SavedTactics {
            enabled: false,
            dirty: false,
            preset_type: 2,
            preset_index: 1,
            entries: vec![entry(5), entry(6), entry(7)],
            preset_list: vec![4, 9],
            custom: vec![vec![entry(1)], Vec::new(), Vec::new()],
        };
        restore_tactics(&mut world, hero, &saved);
        assert_eq!(tactics_of(&world, hero), Some(saved.clone()));
        let data = paragon_core::tactics_of(&world, hero).unwrap();
        assert_eq!(data.entries[2].condition_object, Some(12));
        assert_eq!(data.entries[2].target_object, None);
        assert!(
            !paragon_core::party_ai(&world, hero),
            "the table's Enabled is the party AI switch"
        );
        // A creature outside the pool has none, and a save's table for it is let go.
        let stranger = world.add(
            paragon_core::ObjectType::Creature,
            "x",
            "x",
            paragon_core::OBJECT_INVALID,
            [0.0; 3],
        );
        restore_tactics(&mut world, stranger, &saved);
        assert_eq!(tactics_of(&world, stranger), None);
    }

    /// A command under way in the game's own save keeps the sub-actions the host gives for it, and a load puts them back for
    /// the host: a wait goes on from where it was, not from its start (#360).
    #[test]
    fn a_wait_under_way_is_saved_with_its_sub_actions() {
        let mut world = World::default();
        let hero = world.hero();
        world.add_command(
            hero,
            CommandData {
                kind: WAIT,
                floats: vec![3.0],
                ..CommandData::default()
            },
        );
        world.start_next(hero);
        let live = |_: u32, _: &CommandData| {
            Some(vec![Subaction {
                kind: paragon_core::SUBACTION_WAIT,
                elapsed_ms: 1000,
                length_ms: 3000,
                ints: vec![3000],
                ..Subaction::default()
            }])
        };
        let (queue, current, subs) = commands_of(&world, hero, &live);
        assert!(queue.is_empty());
        let saved = subs.expect("given");
        assert_eq!(
            (saved[0].kind, saved[0].elapsed_ms, saved[0].length_ms),
            (36, 1000, 3000)
        );
        let mut fresh = World::default();
        let hero = fresh.hero();
        restore_commands(&mut fresh, hero, current.as_ref(), &[], Some(&saved));
        let resumed = fresh.get(hero).unwrap().resumed.clone().expect("its sub-actions");
        assert_eq!(
            (resumed[0].kind, resumed[0].elapsed_ms, resumed[0].length_ms),
            (36, 1000, 3000)
        );
    }

    /// A command under way that the host has no sub-actions for (an attack, a move) goes into the queue's front with none
    /// under way: the empty list a `.das` writer would make of "none" means a finished command, which ends it on a load.
    #[test]
    fn an_unresumable_command_under_way_is_saved_at_the_queues_front() {
        let mut world = World::default();
        let hero = world.hero();
        for kind in [ATTACK, WAIT] {
            world.add_command(
                hero,
                CommandData {
                    kind,
                    ..CommandData::default()
                },
            );
        }
        world.start_next(hero);
        let (queue, current, subs) = commands_of(&world, hero, &|_, _| None);
        assert!(current.is_none() && subs.is_none());
        assert_eq!(
            queue.iter().map(|c| i32::from(c.kind)).collect::<Vec<_>>(),
            vec![ATTACK, WAIT]
        );
        // One a load put back and the host has not taken up is written back as it came.
        let mut fresh = World::default();
        let hero = fresh.hero();
        let command = SavedCommand {
            kind: WAIT as u8,
            ..SavedCommand::default()
        };
        let sub = SavedSubaction {
            kind: 36,
            length_ms: 500,
            ..SavedSubaction::default()
        };
        restore_commands(&mut fresh, hero, Some(&command), &[], Some(&[sub]));
        let (_, current, subs) = commands_of(&fresh, hero, &|_, _| None);
        assert_eq!(current.map(|c| c.kind), Some(WAIT as u8));
        assert_eq!(subs.map(|l| l[0].length_ms), Some(500));
    }

    /// A save of the original keeps the command under way with its sub-actions: it goes back as the current command, not
    /// in the queue, with them for the host.
    #[test]
    fn the_command_under_way_comes_back_current_with_its_sub_actions() {
        let mut world = World::default();
        let hero = world.hero();
        let animation = SavedCommand {
            kind: 14,
            data: DataArrays {
                ints: vec![800, 0, 15, 0, 0, 0, 0, 0],
                bools: vec![0, 0, 0, 0, 1],
                ..DataArrays::default()
            },
            ..SavedCommand::default()
        };
        let subs = [SavedSubaction {
            kind: 37,
            elapsed_ms: 1500,
            length_ms: 4000,
            ..SavedSubaction::default()
        }];
        restore_commands(&mut world, hero, Some(&animation), &[], Some(&subs));
        let o = world.get(hero).unwrap();
        assert_eq!(o.current.as_ref().map(|c| c.kind), Some(14));
        assert!(o.commands.is_empty());
        let resumed = o.resumed.as_ref().expect("its sub-actions");
        assert_eq!(
            (resumed[0].kind, resumed[0].elapsed_ms, resumed[0].length_ms),
            (37, 1500, 4000)
        );
        // Of a save with no list (0x00747199 reads it apart): it stays current with an empty list, which the first step
        // ends. Paragon's writer never writes this; it queues a command it cannot say at the front (`commands_of`).
        restore_commands(&mut world, hero, Some(&animation), &[], None);
        let o = world.get(hero).unwrap();
        assert_eq!(o.current.as_ref().map(|c| c.kind as u8), Some(animation.kind));
        assert!(o.commands.is_empty() && o.finished.is_some() && o.resumed.is_none());
    }
}
