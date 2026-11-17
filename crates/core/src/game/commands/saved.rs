//! A command as a save holds it, and the script world's command made from it and back. A save keeps a command as the exe's
//! record: its type, its two bytes and its parameter block (`Command::Write` 0x007439C0 and `Command::Read` 0x00744DF0,
//! the block by `CDataArrays::WriteToSave` 0x00A5AA60 and `CDataArrays::ReadFromSave` 0x00A5BAD0, each array whole and by
//! index; DAOLib dev/script_commands/commands.md). The script world keeps a command as its constructors make it
//! ([`CommandData`]), which differs for a few kinds: a wait's milliseconds are seconds here, an animation's ints are the
//! script's arguments in their order, a move's two vectors are a [`Location`].
//!
//! What a load does with them (DAOLib dev/SAVES.md): the common object read (0x00698ED0) restores an object's commands and
//! action queue only on a saved game's load, not when an area comes back from the kept list. The restore (0x00744DF0,
//! 0x00747100) puts the queue back in order and the command under way as the current one with its sub-actions raw, its
//! start handler not called: it resumes (SAVES.md :92), and is never in the queue (:98).

use super::{
    ATTACK, CommandData, FLY, JUMP_TO_LOCATION, Location, MOVE_TO_LOCATION, MOVE_TO_POINTS, PLAY_ANIMATION, Subaction,
    TURN, USE_ABILITY, WAIT,
};
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

/// The exe's parameter block as a save holds it (`CDataArrays`): each array whole, by index, as the constructors' setters
/// left it. Its quaternions, which no command made here uses, are not carried.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DataArrays {
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    /// The flags, each the int the save's list holds (0x4103).
    pub flags: Vec<i32>,
    pub objects: Vec<u32>,
    pub strings: Vec<String>,
    pub vectors: Vec<Vec3>,
}

/// A command of an object's queue, or the one it has under way, as a save holds it (`CMD1`): commands.gda's row, the
/// static byte (0x4154), the player-issued word (0x4156, where the save has it) and the parameter block (0x4155).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedCommand {
    pub kind: u8,
    pub is_static: bool,
    pub player_issued: bool,
    pub data: DataArrays,
}

/// The first of a move through points' places among its vectors: vector 5 + i is place i (0x00673280).
const POINTS_FIRST_VECTOR: usize = 5;

impl CommandData {
    /// A command of a save as the script world keeps it. `area` is the owner's, and `facing` its own: the exe's command
    /// keeps no area, and a move that saved no orientation does not turn.
    ///
    /// A move's, a flight's and a jump's vector 1 is the location's orientation vector as the constructor copied it
    /// (`CommandMoveToLocation` 0x0066F080: `CDataArrays::SetVector(1, ..)` at 0x0066F1D2 of the location's +0x10 to
    /// +0x18), which the save writes and reads back raw: it is kept as it is ([`Location::with_vector`]), not made a facing
    /// and a vector again.
    pub fn from_saved(c: &SavedCommand, area: u32, facing: f32) -> Self {
        let d = &c.data;
        let int = |i: usize| d.ints.get(i).copied().unwrap_or(0);
        let flag = |i: usize| d.flags.get(i).is_some_and(|b| *b != 0);
        let at = |position: Vec3, toward: Option<Vec3>| {
            let place = Location {
                area,
                position,
                facing,
                orientation: None,
            };
            match toward {
                Some(v) => place.with_vector(v),
                None => place.unoriented(),
            }
        };
        let mut out = CommandData {
            kind: i32::from(c.kind),
            ints: d.ints.clone(),
            floats: d.floats.clone(),
            objects: d.objects.clone(),
            strings: d.strings.clone(),
            flags: d.flags.iter().map(|b| *b != 0).collect(),
            is_static: c.is_static,
            // The record's player-issued word, field 0x4156 where the save has it (`Command::Read` 0x00744DF0, read at
            // 0x00744E6C).
            player_issued: c.player_issued,
            ..CommandData::default()
        };
        match out.kind {
            // Int 0 the milliseconds (CommandWait, 0x0066FDB0).
            WAIT => {
                out.ints.clear();
                out.floats = vec![int(0).max(0) as f32 / crate::ai::ai_slice::MS_PER_SECOND];
            }
            // Int 0 the animation, int 2 the loops, int 7 the blend (2: none), flag 4 play next (0x0066FC20); as
            // the script's arguments, in their order.
            PLAY_ANIMATION => {
                out.ints = vec![int(0), int(2), i32::from(flag(4)), i32::from(int(7) != 2)];
                out.floats.clear();
            }
            // Vector 0 the direction (0x0066E9D0).
            TURN => out.vectors.clone_from(&d.vectors),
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
                out.location = d.vectors.first().map(|p| at(*p, d.vectors.get(1).copied()));
            }
            FLY => out.location = d.vectors.first().map(|p| at(*p, d.vectors.get(1).copied())),
            // The same, and object 0 the location's area (0x00670010).
            JUMP_TO_LOCATION => {
                let area = out.objects.first().copied().unwrap_or(area);
                out.objects.clear();
                out.location = d.vectors.first().map(|p| Location {
                    area,
                    ..at(*p, d.vectors.get(1).copied())
                });
            }
            // Vector 5 + i the places' positions alone (0x00673280).
            MOVE_TO_POINTS => {
                out.locations = d
                    .vectors
                    .iter()
                    .skip(POINTS_FIRST_VECTOR)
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

    /// The command as a save keeps it: the exe's layout, which [`Self::from_saved`] reads back.
    ///
    /// A place's vector 1 is its orientation vector as the location holds it ([`Location::vector`]: the vector kept,
    /// else the flat unit direction of its facing). A place with no orientation at all (the empty vector of
    /// [`Location::unoriented`]: a click's move, which `QueueMoveToLocation` 0x0069EF30 builds with vector 0 alone) writes
    /// none.
    pub fn to_saved(&self) -> SavedCommand {
        let mut d = DataArrays {
            ints: self.ints.clone(),
            floats: self.floats.clone(),
            flags: self.flags.iter().map(|b| i32::from(*b)).collect(),
            objects: self.objects.clone(),
            strings: self.strings.clone(),
            vectors: Vec::new(),
        };
        let int = |i: usize| self.ints.get(i).copied().unwrap_or(0);
        let float = |i: usize| self.floats.get(i).copied().unwrap_or(0.0);
        let place = |l: &Location| {
            let toward = (l.orientation != Some(Vec3::ZERO)).then(|| l.vector());
            std::iter::once(l.position).chain(toward)
        };
        match self.kind {
            WAIT => {
                d.ints = vec![(float(0).max(0.0) * crate::ai::ai_slice::MS_PER_SECOND).round() as i32];
                d.floats.clear();
            }
            // The explicit next and the lead are the data's ints 4 and 5 (the idle twitch's lead of 400, `UpdateIdleTwitch`
            // 0x006AB6E0 at 0x006AB890), and a queued block's blend its int 7 (`QueuePlayAnimation` 0x0073D150), which
            // `Commands::PlayAnimationStart` (0x00744870) copies to the play's sub-action.
            PLAY_ANIMATION => {
                use super::animation::{BLOCK_BLEND_FOLLOW_ON, BLOCK_BLEND_INT};
                let blend = if self.ints.len() > 3 && int(3) == 0 {
                    2
                } else if int(BLOCK_BLEND_INT) == BLOCK_BLEND_FOLLOW_ON {
                    BLOCK_BLEND_FOLLOW_ON
                } else {
                    0
                };
                d.ints = vec![int(0), 0, int(1), 0, int(4), int(5), 0, blend];
                d.flags = vec![0, 0, 0, 0, i32::from(int(2) != 0)];
                d.floats.clear();
            }
            TURN => d.vectors.clone_from(&self.vectors),
            ATTACK => d.ints = vec![0, 0, int(0)],
            USE_ABILITY => {
                d.ints = vec![int(0)];
                d.vectors = vec![self.location.map_or(Vec3::ZERO, |l| l.position)];
                d.floats = vec![self.floats.first().copied().unwrap_or(-1.0)];
                d.objects = vec![self.objects.first().copied().unwrap_or(OBJECT_INVALID), OBJECT_INVALID];
            }
            MOVE_TO_LOCATION | FLY | JUMP_TO_LOCATION => {
                d.ints.clear();
                d.vectors = self.location.iter().flat_map(place).collect();
                if self.kind == JUMP_TO_LOCATION {
                    d.objects = self.location.iter().map(|l| l.area).collect();
                }
            }
            MOVE_TO_POINTS => {
                d.vectors = vec![Vec3::ZERO; POINTS_FIRST_VECTOR];
                d.vectors.extend(self.locations.iter().map(|l| l.position));
            }
            _ => {}
        }
        SavedCommand {
            kind: self.kind as u8,
            is_static: self.is_static,
            player_issued: self.player_issued,
            data: d,
        }
    }
}

/// The sub-actions of an object's command under way, as the host can say them now.
pub type LiveSubactions<'a> = &'a dyn Fn(u32, &CommandData) -> Option<Vec<Subaction>>;

impl World {
    /// An object's saved commands put back (a saved game's load): the queue in order, and the command under way as the
    /// current one with its saved sub-actions (`subactions` none where the save has no list: it stays current with an
    /// empty list, which its first step ends, as 0x00747199 reads the two apart). The restore itself is
    /// [`World::restore_commands`] (0x00744DF0, 0x00747100; DAOLib dev/SAVES.md :92); a move that saved no orientation
    /// takes the object's own facing.
    pub fn load_commands(
        &mut self,
        object: u32,
        current: Option<&SavedCommand>,
        queued: &[SavedCommand],
        subactions: Option<Vec<Subaction>>,
    ) {
        let Some(o) = self.get(object) else { return };
        let (area, facing) = (o.area, o.facing());
        if current.is_none() && queued.is_empty() {
            return;
        }
        self.restore_commands(
            object,
            current.map(|c| CommandData::from_saved(c, area, facing)),
            queued
                .iter()
                .map(|c| CommandData::from_saved(c, area, facing))
                .collect(),
            subactions,
        );
    }

    /// An object's commands as a save keeps them: its queue, the command under way and that command's sub-actions
    /// (`SubAction::Write` 0x00743C70, from `CCObject::SaveToStruct` 0x00697EE0, which writes the action queue whole). The
    /// sub-actions are an empty list for a command all done (it ends with success on a load), those the body gives for an
    /// animation, an ExecuteEffect or a move through points (`live`), a load's not yet taken up (`Object::resumed`), else
    /// the list as it is ([`crate::game::carry_out::SubActionList::saved`]): the command under way always comes back
    /// under way.
    pub fn saved_commands(
        &self,
        object: u32,
        live: LiveSubactions<'_>,
    ) -> (Vec<SavedCommand>, Option<SavedCommand>, Option<Vec<Subaction>>) {
        let Some(o) = self.get(object) else {
            return (Vec::new(), None, None);
        };
        let queue: Vec<SavedCommand> = o.commands.iter().map(CommandData::to_saved).collect();
        let Some(current) = o.current.as_ref() else {
            return (queue, None, None);
        };
        let subs = if self.finished(object) {
            Vec::new()
        } else {
            live(object, current)
                .or_else(|| o.resumed.clone())
                .unwrap_or_else(|| o.sub_actions.saved(current))
        };
        (queue, Some(current.to_saved()), Some(subs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::commands::{MOVE_TO_OBJECT, SHEATHING, START_CONVERSATION, SUBACTION_WAIT, USE_OBJECT};

    const AREA: u32 = 77;
    const FACING: f32 = 33.0;

    /// A command of the script world written and read back is itself (the area and ids aside).
    fn round_trip(c: CommandData) -> CommandData {
        CommandData::from_saved(&c.to_saved(), AREA, FACING)
    }

    fn at(position: [f32; 3], facing: f32) -> Location {
        Location {
            area: AREA,
            position: Vec3::from_array(position),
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
        let saved = order.to_saved();
        assert!(saved.player_issued);
        assert!(saved.data.flags.is_empty(), "no data flag carries it");
        assert!(round_trip(order).player_issued);
    }

    /// `Command::Read` (0x00744DF0) sets the type from field 0x4152 (`SetType` at 0x00744E3E): the saved row is the
    /// loaded command's kind.
    #[test]
    fn read_0x00744df0_takes_the_saved_type() {
        for kind in [WAIT, USE_OBJECT, START_CONVERSATION, SHEATHING] {
            let saved = SavedCommand {
                kind: kind as u8,
                ..SavedCommand::default()
            };
            assert_eq!(CommandData::from_saved(&saved, AREA, FACING).kind, kind);
        }
    }

    /// `Command::Read` (0x00744DF0) stores the static byte of field 0x4154 to +0xC (0x00744E62), set or clear.
    #[test]
    fn read_0x00744df0_takes_the_static_byte() {
        for is_static in [false, true] {
            let saved = SavedCommand {
                kind: USE_OBJECT as u8,
                is_static,
                ..SavedCommand::default()
            };
            assert_eq!(CommandData::from_saved(&saved, AREA, FACING).is_static, is_static);
        }
    }

    /// `Command::Read` (0x00744DF0) reads field 0x4156 only where the record has it (HasField at 0x00744E65): a record
    /// without it loads as the new record's 0, not player-issued.
    #[test]
    fn read_0x00744df0_a_record_without_the_player_issued_field_is_not_the_players() {
        let saved = SavedCommand {
            kind: USE_OBJECT as u8,
            ..SavedCommand::default()
        };
        assert!(!CommandData::from_saved(&saved, AREA, FACING).player_issued);
    }

    /// `Command::Read` (0x00744DF0) reads the block of struct field 0x4155 whole into the command's arrays
    /// (`CDataArrays::ReadFromSave` at 0x00744F97), and a record with no block (0x00744E9E skips the read) has none.
    #[test]
    fn read_0x00744df0_takes_the_parameter_block_whole_or_none() {
        let saved = SavedCommand {
            kind: USE_OBJECT as u8,
            data: DataArrays {
                ints: vec![3, -7],
                floats: vec![0.5],
                flags: vec![0, 1],
                objects: vec![4, 9],
                strings: vec!["a".into(), "b".into()],
                vectors: Vec::new(),
            },
            ..SavedCommand::default()
        };
        let c = CommandData::from_saved(&saved, AREA, FACING);
        assert_eq!(c.ints, [3, -7]);
        assert_eq!(c.floats, [0.5]);
        assert_eq!(c.flags, [false, true]);
        assert_eq!(c.objects, [4, 9]);
        assert_eq!(c.strings, ["a", "b"]);
        let bare = CommandData::from_saved(
            &SavedCommand {
                kind: USE_OBJECT as u8,
                ..SavedCommand::default()
            },
            AREA,
            FACING,
        );
        assert!(bare.ints.is_empty() && bare.floats.is_empty() && bare.flags.is_empty());
        assert!(bare.objects.is_empty() && bare.strings.is_empty() && bare.vectors.is_empty());
    }

    /// `Command::Read` (0x00744DF0) reads no sequence id on a save's load (its GFF4 branch calls no `SetSequence`): a
    /// command saved and loaded back has a new id, not the one it had.
    #[test]
    fn read_0x00744df0_gives_a_loaded_command_a_new_id() {
        let mut world = World::default();
        let hero = world.hero();
        world.add_command(
            hero,
            CommandData {
                kind: USE_OBJECT,
                objects: vec![4],
                ..CommandData::default()
            },
        );
        let before = world.get(hero).unwrap().commands[0].id;
        let (queue, current, subs) = world.saved_commands(hero, &|_: u32, _: &CommandData| None);
        assert!(current.is_none());
        world.load_commands(hero, None, &queue, subs);
        let o = world.get(hero).unwrap();
        assert_eq!(o.commands.len(), 1);
        assert_ne!(o.commands[0].id, before);
        assert_ne!(o.commands[0].id, 0);
    }

    /// `Command::Read` (0x00744DF0) reads no +8, so a command that was silent loads as one that sends COMMAND_COMPLETE.
    #[test]
    fn read_0x00744df0_a_loaded_command_is_never_silent() {
        let quiet = CommandData {
            kind: SHEATHING,
            ints: vec![1, 1500],
            silent: true,
            ..CommandData::default()
        };
        assert!(!round_trip(quiet).silent);
    }

    #[test]
    fn a_wait_is_the_exes_milliseconds_in_a_save() {
        let wait = CommandData {
            kind: WAIT,
            floats: vec![1.5],
            ..CommandData::default()
        };
        let saved = wait.to_saved();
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
        assert_eq!(CommandData::from_saved(&original, AREA, FACING).floats, [1.0]);
    }

    #[test]
    fn an_animation_is_read_from_the_exes_ints_and_flag() {
        // A creature of a real save plays animation 800, 15 loops, play next off, blend on.
        let original = SavedCommand {
            kind: 14,
            data: DataArrays {
                ints: vec![800, 0, 15, 0, 0, 0, 0, 0],
                flags: vec![0, 0, 0, 0, 1],
                ..DataArrays::default()
            },
            ..SavedCommand::default()
        };
        let c = CommandData::from_saved(&original, AREA, FACING);
        assert_eq!(c.ints, [800, 15, 1, 1]);
        let played = CommandData {
            kind: PLAY_ANIMATION,
            ints: vec![640, -1, 0, 0],
            ..CommandData::default()
        };
        let saved = played.to_saved();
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
        assert_eq!((l.area, l.position.to_array()), (AREA, [1.0, 2.0, 3.0]));
        assert!((l.facing - 90.0).abs() < 1e-3);
        let jump = CommandData {
            kind: JUMP_TO_LOCATION,
            location: Some(at([4.0, 5.0, 6.0], -45.0)),
            ..CommandData::default()
        };
        let saved = jump.to_saved();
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
        assert_eq!(points.to_saved().data.vectors.len(), 7);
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
                flags: vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1],
                vectors: vec![Vec3::new(16.25, 233.3, 31.0)],
                ..DataArrays::default()
            },
            ..SavedCommand::default()
        };
        let c = CommandData::from_saved(&original, AREA, FACING);
        assert_eq!(c.location, Some(at([16.25, 233.3, 31.0], FACING).unoriented()));
        assert_eq!(c.location.and_then(|l| l.turn()), None);
        assert_eq!(c.to_saved().data.vectors, vec![Vec3::new(16.25, 233.3, 31.0)]);
        assert!(c.flag(crate::game::commands::FLAG_RUN));
        assert!(c.flag(12));
    }

    /// The exe's move keeps the location's orientation vector as its vector 1 (`CDataArrays::SetVector(1, ..)` at
    /// 0x0066F1D2), and a save holds the block's vectors raw (`CDataArrays::WriteToSave` 0x00A5AA60, `ReadFromSave`
    /// 0x00A5BAD0): one that is neither level nor unit comes back as it was saved, and is written again bit for bit.
    #[test]
    fn a_moves_orientation_vector_is_kept_as_the_save_holds_it() {
        /// Fixture: a tilted vector that is not unit, which a facing could not carry.
        const TILTED: Vec3 = Vec3::new(0.6, 0.0, 1.6);
        let position = Vec3::new(1.0, 2.0, 3.0);
        for kind in [MOVE_TO_LOCATION, FLY, JUMP_TO_LOCATION] {
            let original = SavedCommand {
                kind: kind as u8,
                data: DataArrays {
                    objects: vec![AREA],
                    vectors: vec![position, TILTED],
                    ..DataArrays::default()
                },
                ..SavedCommand::default()
            };
            let c = CommandData::from_saved(&original, AREA, FACING);
            let l = c.location.expect("a place");
            assert_eq!(l.orientation, Some(TILTED), "kind {kind}");
            assert_eq!(l.vector(), TILTED);
            // Its facing is the vector's as `GetFacingFromLocation` (0x0065B630) reads it.
            assert_eq!(l.facing, TILTED.normalized().to_angle());
            assert_eq!(c.to_saved().data.vectors, vec![position, TILTED]);
        }
        // One straight up is kept as it is, and is a turn: `TurnToward` (0x007A51F0) measures its length in three dimensions
        // (sub-action 42, `Turn` 0x007A6BA0).
        let up = SavedCommand {
            kind: MOVE_TO_LOCATION as u8,
            data: DataArrays {
                vectors: vec![position, Vec3::Z],
                ..DataArrays::default()
            },
            ..SavedCommand::default()
        };
        let c = CommandData::from_saved(&up, AREA, FACING);
        assert_eq!(c.location.and_then(|l| l.turn()), Some(Vec3::Z));
        assert_eq!(c.to_saved().data.vectors, vec![position, Vec3::Z]);
    }

    /// A move made from a facing writes that facing's direction (`Vector3::FromAngle` 0x004EAE30, as the exe's location
    /// holds it), and a load and a second save give the same vector to the bit: it does not pass through an angle again.
    #[test]
    fn a_move_made_from_a_facing_is_saved_the_same_twice() {
        let go = CommandData {
            kind: MOVE_TO_LOCATION,
            ints: vec![1],
            flags: vec![false, true],
            location: Some(at([3.0, 4.0, 0.0], 90.0)),
            ..CommandData::default()
        };
        let first = go.to_saved();
        assert_eq!(
            first.data.vectors,
            vec![Vec3::new(3.0, 4.0, 0.0), Vec3::from_angle(90.0)]
        );
        let second = CommandData::from_saved(&first, AREA, FACING).to_saved();
        assert_eq!(second, first);
    }

    #[test]
    fn the_other_constructors_come_back_as_they_went() {
        for c in [
            crate::game::commands::command_turn(120.0),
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
        let seconds = |ms: i32| ms as f32 / crate::ai::ai_slice::MS_PER_SECOND;
        world.load_commands(hero, Some(&wait(CURRENT_MS)), &QUEUED_MS.map(wait), None);
        let o = world.get(hero).unwrap();
        assert_eq!(o.current.as_ref().map(|c| c.floats[0]), Some(seconds(CURRENT_MS)));
        assert_eq!(
            o.commands.iter().map(|c| c.floats[0]).collect::<Vec<_>>(),
            QUEUED_MS.map(seconds)
        );
        let ids: Vec<u64> = o.current.iter().chain(&o.commands).map(|c| c.id).collect();
        assert!(ids.iter().all(|i| *i != 0) && ids[0] != ids[1] && ids[1] != ids[2]);
        // And back out: the command under way with its empty list (done), the queue behind it.
        let (queued, current, subs) = world.saved_commands(hero, &|_, _| None);
        assert_eq!(queued.len(), QUEUED_MS.len());
        assert_eq!(current.map(|c| c.data.ints), Some(vec![CURRENT_MS]));
        assert_eq!(subs.map(|l| l.len()), Some(0));
    }

    /// `CCObject::SaveToStruct` (0x00697EE0) writes the command list (+0x2CC) from its front, one struct a command at the
    /// index it has in the list (0x00698245 to 0x006982AB), and a blank action queue where no command is under way
    /// (+0x2DC null, 0x006982F1): three queued and none started are saved in their order with none under way.
    #[test]
    fn save_to_struct_0x00697ee0_writes_the_queue_in_its_order_and_none_under_way() {
        let mut world = World::default();
        let hero = world.hero();
        for seconds in [1.0, 2.0, 3.0] {
            world.add_command(
                hero,
                CommandData {
                    kind: WAIT,
                    floats: vec![seconds],
                    ..CommandData::default()
                },
            );
        }
        let (queue, current, subs) = world.saved_commands(hero, &|_: u32, _: &CommandData| None);
        assert!(current.is_none() && subs.is_none());
        let seconds: Vec<Vec<f32>> = queue
            .iter()
            .map(|c| CommandData::from_saved(c, AREA, FACING).floats)
            .collect();
        assert_eq!(seconds, [[1.0], [2.0], [3.0]]);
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
        world.start_next(hero, None);
        // A second into its three, as the runner leaves it.
        world.get_mut(hero).unwrap().sub_actions =
            crate::game::carry_out::SubActionList::of(vec![crate::game::carry_out::Entry {
                action: crate::game::carry_out::SubAction::Wait { ms: 3000 },
                uninterruptible: false,
                spent_ms: 1000,
                length_ms: 3000,
            }]);
        let (queue, current, subs) = world.saved_commands(hero, &|_, _| None);
        assert!(queue.is_empty());
        let saved = subs.expect("given");
        assert_eq!(
            (saved[0].kind, saved[0].elapsed_ms, saved[0].length_ms),
            (36, 1000, 3000)
        );
        let mut fresh = World::default();
        let hero = fresh.hero();
        fresh.load_commands(hero, current.as_ref(), &[], Some(saved));
        let o = fresh.get(hero).unwrap();
        let back = o.sub_actions.saved(o.current.as_ref().expect("under way"));
        assert_eq!((back[0].kind, back[0].elapsed_ms, back[0].length_ms), (36, 1000, 3000));
    }

    /// A command under way that the body has no sub-actions for (an attack, a move) is saved under way with its list's
    /// own steps (`CCObject::SaveToStruct` 0x00697EE0 writes the action queue whole), the queue behind it.
    #[test]
    fn a_command_under_way_the_body_says_nothing_of_is_saved_with_its_list() {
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
        world.start_next(hero, None);
        let (queue, current, subs) = world.saved_commands(hero, &|_, _| None);
        assert_eq!(current.map(|c| i32::from(c.kind)), Some(ATTACK));
        assert_eq!(
            subs.map(|l| l.iter().map(|s| s.kind).collect::<Vec<_>>()),
            Some(vec![4])
        );
        assert_eq!(queue.iter().map(|c| i32::from(c.kind)).collect::<Vec<_>>(), vec![WAIT]);
        // One a load put back and the host has not taken up is written back as it came.
        let mut fresh = World::default();
        let hero = fresh.hero();
        let command = saved_carried();
        let sub = Subaction {
            kind: 42,
            length_ms: 500,
            ..Subaction::default()
        };
        fresh.load_commands(hero, Some(&command), &[], Some(vec![sub]));
        let (_, current, subs) = fresh.saved_commands(hero, &|_, _| None);
        assert_eq!(
            current.map(|c| c.kind),
            Some(crate::game::commands::PLAY_ANIMATION as u8)
        );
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
                flags: vec![0, 0, 0, 0, 1],
                ..DataArrays::default()
            },
            ..SavedCommand::default()
        };
        let subs = vec![Subaction {
            kind: 37,
            elapsed_ms: 1500,
            length_ms: 4000,
            ..Subaction::default()
        }];
        world.load_commands(hero, Some(&animation), &[], Some(subs));
        let o = world.get(hero).unwrap();
        assert_eq!(o.current.as_ref().map(|c| c.kind), Some(14));
        assert!(o.commands.is_empty());
        let resumed = o.resumed.as_ref().expect("its sub-actions");
        assert_eq!(
            (resumed[0].kind, resumed[0].elapsed_ms, resumed[0].length_ms),
            (37, 1500, 4000)
        );
        // Of a save with no list (0x00747199 reads it apart): it stays current with an empty list, which the first step
        // ends. Paragon's writer never writes this; it queues a command it cannot say at the front (`saved_commands`).
        world.load_commands(hero, Some(&animation), &[], None);
        let o = world.get(hero).unwrap();
        assert_eq!(o.current.as_ref().map(|c| c.kind as u8), Some(animation.kind));
        assert!(o.commands.is_empty() && o.resumed.is_none());
        assert!(world.finished(hero));
    }

    /// Fixture: a wait as a save holds it, its milliseconds int 0.
    /// An animation saved under way: a command the body's state carries, whose saved records the load keeps for it as
    /// read.
    fn saved_carried() -> SavedCommand {
        SavedCommand {
            kind: crate::game::commands::PLAY_ANIMATION as u8,
            ..SavedCommand::default()
        }
    }

    fn saved_wait(ms: i32) -> SavedCommand {
        SavedCommand {
            kind: WAIT as u8,
            data: DataArrays {
                ints: vec![ms],
                ..DataArrays::default()
            },
            ..SavedCommand::default()
        }
    }

    /// `CurrentActionQueue::Read` (0x00747100) reads the command of reference 0x4150 into the action queue's command
    /// (`Command::Read` at 0x0074716B), not the object's queue, and calls no start handler: it is current, the queue is
    /// the saved queue alone, and nothing marks it finished.
    #[test]
    fn current_action_queue_read_0x00747100_puts_the_saved_command_under_way() {
        let mut world = World::default();
        let hero = world.hero();
        let subs = vec![Subaction {
            kind: SUBACTION_WAIT,
            elapsed_ms: 200,
            length_ms: 900,
            ..Subaction::default()
        }];
        world.load_commands(hero, Some(&saved_wait(900)), &[saved_wait(100)], Some(subs));
        let o = world.get(hero).unwrap();
        assert_eq!(
            o.current.as_ref().map(|c| (c.kind, c.floats.clone())),
            Some((WAIT, vec![0.9]))
        );
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.commands[0].floats, [0.1]);
        assert!(!world.finished(hero));
    }

    /// `CurrentActionQueue::Read` (0x00747100) reads the 0x415A list apart from the command (0x00747183 follows both
    /// branches): a command under way with no list has the empty list the queue starts with, so its first step ends it.
    #[test]
    fn current_action_queue_read_0x00747100_a_command_with_no_list_has_an_empty_one() {
        let mut world = World::default();
        let hero = world.hero();
        world.load_commands(hero, Some(&saved_wait(500)), &[], None);
        let o = world.get(hero).unwrap();
        assert_eq!(o.current.as_ref().map(|c| c.kind), Some(WAIT));
        assert!(o.resumed.is_none());
        assert!(world.finished(hero));
    }

    /// `CurrentActionQueue::Read` (0x00747100) appends each sub-action in the list's order (push_back at 0x00747209),
    /// dropping none: `SubAction::Read` (0x00744FC0) always answers true.
    #[test]
    fn current_action_queue_read_0x00747100_keeps_every_sub_action_in_order() {
        let mut world = World::default();
        let hero = world.hero();
        let subs: Vec<Subaction> = [36, 37, 42]
            .into_iter()
            .map(|kind| Subaction {
                kind,
                ..Subaction::default()
            })
            .collect();
        world.load_commands(hero, Some(&saved_carried()), &[], Some(subs));
        let resumed = world.get(hero).unwrap().resumed.clone().expect("the list");
        assert_eq!(resumed.iter().map(|s| s.kind).collect::<Vec<_>>(), [36, 37, 42]);
    }

    /// `SubAction::Read` (0x00744FC0), called for each element by `CurrentActionQueue::Read` (0x00747100), reads every field
    /// raw: the bytes, the four millisecond dwords and the data as saved, none rebased.
    #[test]
    fn current_action_queue_read_0x00747100_reads_each_sub_action_raw() {
        let mut world = World::default();
        let hero = world.hero();
        let sub = Subaction {
            kind: SUBACTION_WAIT,
            flag: true,
            interruptable: 1,
            elapsed_ms: 1200,
            last_ms: 1150,
            length_ms: 3000,
            delay_ms: 250,
            ints: vec![3000],
            flags: vec![true, false],
            floats: vec![0.25],
            ..Subaction::default()
        };
        world.load_commands(hero, Some(&saved_carried()), &[], Some(vec![sub.clone()]));
        assert_eq!(world.get(hero).unwrap().resumed, Some(vec![sub]));
    }

    /// The sub-action of a hero's turn loaded from `sub`, as the hero then holds it for its body to resume from.
    fn read_back(sub: Subaction) -> Subaction {
        let mut world = World::default();
        let hero = world.hero();
        world.load_commands(hero, Some(&saved_carried()), &[], Some(vec![sub]));
        let mut resumed = world.get(hero).unwrap().resumed.clone().expect("the list");
        assert_eq!(resumed.len(), 1);
        resumed.remove(0)
    }

    /// `SubAction::Read` (0x00744FC0) reads the type, field 0x415B, raw (GetRawDword at 0x00744FFE into +0x0).
    #[test]
    fn subaction_read_0x00744fc0_keeps_the_type_as_saved() {
        for kind in [SUBACTION_WAIT, 0, 99] {
            let sub = Subaction {
                kind,
                ..Subaction::default()
            };
            assert_eq!(read_back(sub).kind, kind);
        }
    }

    /// `SubAction::Read` (0x00744FC0) makes the core byte, field 0x415C, a bool (SETNZ at 0x00745024): set and clear are kept.
    #[test]
    fn subaction_read_0x00744fc0_keeps_the_core_byte_as_a_bool() {
        for flag in [true, false] {
            let sub = Subaction {
                flag,
                ..Subaction::default()
            };
            assert_eq!(read_back(sub).flag, flag);
        }
    }

    /// `SubAction::Read` (0x00744FC0) widens the interruptable byte, field 0x415D, with no sign (MOVZX at 0x0074503F): a
    /// high byte stays the same unsigned value.
    #[test]
    fn subaction_read_0x00744fc0_keeps_the_interruptable_byte_unsigned() {
        for interruptable in [0, 1, 200, 255] {
            let sub = Subaction {
                interruptable,
                ..Subaction::default()
            };
            assert_eq!(read_back(sub).interruptable, interruptable);
        }
    }

    /// `SubAction::Read` (0x00744FC0) reads the four millisecond dwords, fields 0x415E-0x4161, raw: none is rebased against
    /// a clock, a negative one included.
    #[test]
    fn subaction_read_0x00744fc0_keeps_the_four_ms_fields_raw() {
        let sub = Subaction {
            elapsed_ms: 7,
            last_ms: -3,
            length_ms: 0,
            delay_ms: 123_456,
            ..Subaction::default()
        };
        let back = read_back(sub);
        assert_eq!(
            (back.elapsed_ms, back.last_ms, back.length_ms, back.delay_ms),
            (7, -3, 0, 123_456)
        );
    }

    /// `SubAction::Read` (0x00744FC0) reads the data, struct 0x4162, as saved where the save has it (`ReadFromSave` at
    /// 0x007450E7), and leaves none where it has not (the JZ at 0x007450A3).
    #[test]
    fn subaction_read_0x00744fc0_reads_the_data_only_where_saved() {
        let with = Subaction {
            kind: SUBACTION_WAIT,
            ints: vec![3000, 4],
            flags: vec![false, true],
            floats: vec![0.5],
            objects: vec![9],
            strings: vec!["a".into()],
            vectors: vec![crate::math::Vec3::new(1.0, 2.0, 3.0)],
            quaternions: vec![[0.0, 0.0, 0.0, 1.0]],
            ..Subaction::default()
        };
        assert_eq!(read_back(with.clone()), with);
        let without = Subaction {
            kind: SUBACTION_WAIT,
            ..Subaction::default()
        };
        let back = read_back(without);
        assert!(back.ints.is_empty() && back.flags.is_empty() && back.floats.is_empty());
        assert!(back.objects.is_empty() && back.strings.is_empty());
        assert!(back.vectors.is_empty() && back.quaternions.is_empty());
    }

    /// `CurrentActionQueue::Read` (0x00747100) reads no command where reference 0x4150 is null (0x0074712C): none is under
    /// way, and the saved queue is all the object has.
    #[test]
    fn current_action_queue_read_0x00747100_a_null_reference_leaves_none_under_way() {
        let mut world = World::default();
        let hero = world.hero();
        world.load_commands(hero, None, &[saved_wait(100), saved_wait(200)], None);
        let o = world.get(hero).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.commands.iter().map(|c| c.floats[0]).collect::<Vec<_>>(), [0.1, 0.2]);
    }
}
