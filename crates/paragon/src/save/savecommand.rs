//! The commands and tactics of a save and of the script world (issue #20). The rule of a command's record (what each
//! kind keeps where in the exe's parameter block, and what a load and a save make of a queue) is core's
//! (`paragon_core::game::commands::saved`); here the shim's records are copied into core's plain ones and back, and the
//! tactics' rows likewise.

use bevy::prelude::*;
use daolib_sys::save::{DataArrays, SavedCommand, SavedSubaction, SavedTacticEntry, SavedTactics};
use paragon_core::{
    game::{
        combat::tactics::{Tactic, TacticsData},
        commands::{CommandData, Subaction},
    },
    world::World,
};

/// The shim's record as core's.
fn record(c: &SavedCommand) -> paragon_core::game::commands::saved::SavedCommand {
    let d = &c.data;
    paragon_core::game::commands::saved::SavedCommand {
        kind: c.kind,
        is_static: c.is_static,
        player_issued: c.player_issued,
        data: paragon_core::game::commands::saved::DataArrays {
            ints: d.ints.clone(),
            floats: d.floats.clone(),
            flags: d.bools.clone(),
            objects: d.objects.clone(),
            strings: d.strings.clone(),
            vectors: d
                .vectors
                .iter()
                .copied()
                .map(paragon_core::math::Vec3::from_array)
                .collect(),
        },
    }
}

/// Core's record as the shim's.
fn saved(c: paragon_core::game::commands::saved::SavedCommand) -> SavedCommand {
    let d = c.data;
    SavedCommand {
        kind: c.kind,
        is_static: c.is_static,
        player_issued: c.player_issued,
        data: DataArrays {
            ints: d.ints,
            floats: d.floats,
            bools: d.flags,
            objects: d.objects,
            strings: d.strings,
            vectors: d.vectors.iter().map(|v| v.to_array()).collect(),
            ..DataArrays::default()
        },
    }
}

/// A command of a save as the script world keeps it (`CommandData::from_saved`).
pub fn command_from_saved(c: &SavedCommand, area: u32, facing: f32) -> CommandData {
    CommandData::from_saved(&record(c), area, facing)
}

/// A command of the script world as a save keeps it (`CommandData::to_saved`).
pub fn saved_from_command(c: &CommandData) -> SavedCommand {
    saved(c.to_saved())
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
        vectors: s
            .data
            .vectors
            .iter()
            .copied()
            .map(paragon_core::math::Vec3::from_array)
            .collect(),
        quaternions: s.data.quaternions.clone(),
    }
}

/// An object's saved commands put back (a saved game's load, `World::load_commands`).
pub fn restore_commands(
    world: &mut World,
    object: u32,
    current: Option<&SavedCommand>,
    queued: &[SavedCommand],
    subactions: Option<&[SavedSubaction]>,
) {
    let queued: Vec<_> = queued.iter().map(record).collect();
    world.load_commands(
        object,
        current.map(record).as_ref(),
        &queued,
        subactions.map(|l| l.iter().map(subaction_from_saved).collect()),
    );
}

/// The sub-actions of an object's command under way, as the host can say them now (`scripting::commands::live_of`).
pub type Live<'a> = paragon_core::game::commands::saved::LiveSubactions<'a>;

/// An object's commands as a save keeps them (`World::saved_commands`): its queue, the command under way and that
/// command's sub-actions (`SubAction::Write` 0x00743C70).
pub fn commands_of(
    world: &World,
    object: u32,
    live: Live<'_>,
) -> (Vec<SavedCommand>, Option<SavedCommand>, Option<Vec<SavedSubaction>>) {
    let (queue, current, subs) = world.saved_commands(object, live);
    (
        queue.into_iter().map(saved).collect(),
        current.map(saved),
        subs.map(|l| l.iter().map(subaction_to_saved).collect()),
    )
}

fn subaction_to_saved(s: &Subaction) -> SavedSubaction {
    let bools = paragon_core::game::carry_out::saved_subaction_flags(s.kind, &s.flags);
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
            vectors: s.vectors.iter().map(|v| v.to_array()).collect(),
            quaternions: s.quaternions.clone(),
        },
    }
}

/// A row as `PartyTacticEntry::ReadFromSave` (0x007ADD20) reads it: Enabled 0x41B9, Target 0x41BA, Condition 0x41BB, Command
/// 0x41BC, CommandParam 0x41BD, the item's tag and resref 0x41C5 and 0x41C6 (only where the struct has 0x41C5), the target
/// and condition objects 0x41B2 and 0x41B3 (-1 where absent); DAOLib's reader gives the fields, this makes the row.
fn tactic_from_saved(e: &SavedTacticEntry) -> Tactic {
    Tactic {
        enabled: e.enabled,
        target_type: i32::from(e.target),
        condition: i32::from(e.condition),
        command: e.command,
        param: e.command_param,
        target_object: Tactic::object_from_saved(e.target_object),
        condition_object: Tactic::object_from_saved(e.condition_object),
        // CommandItem (+0xC8) is not in PTE1: a loaded row has none (the ctor's -1) until the screen picks one.
        command_item: paragon_core::scripting::value::OBJECT_INVALID,
        item_tag: e.item_tag.clone(),
        item_resref: e.item_resref.clone(),
    }
}

fn saved_from_tactic(t: &Tactic) -> SavedTacticEntry {
    SavedTacticEntry {
        target_object: Tactic::saved_object(t.target_object),
        condition_object: Tactic::saved_object(t.condition_object),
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
    if !paragon_core::game::combat::tactics::restore_tactics(world, object, data) {
        debug!("load: {object} has saved tactics but is not in the pool");
    }
}

/// A party member's tactics as a save keeps them; none for a creature that has no tactics object.
pub fn tactics_of(world: &World, object: u32) -> Option<SavedTactics> {
    let t = paragon_core::game::combat::tactics::tactics_of(world, object)?;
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
    use paragon_core::game::combat::tactics::SAVED_NO_OBJECT as NO_OBJECT;

    /// The shim's record and core's are the same arrays under two names: one made the other and back is itself, its
    /// vectors bit for bit.
    #[test]
    fn a_record_copied_to_cores_and_back_is_itself() {
        let original = SavedCommand {
            kind: 20,
            is_static: true,
            player_issued: true,
            data: DataArrays {
                ints: vec![1, 2],
                floats: vec![1e-6],
                bools: vec![0, 1, 7],
                objects: vec![9],
                strings: vec!["tag".into()],
                vectors: vec![[16.25, 233.3, 31.0], [0.6, 0.0, 1.6]],
                quaternions: Vec::new(),
            },
        };
        assert_eq!(saved(record(&original)), original);
    }

    /// `SubAction::Write` (0x00743C70) writes the sub-action's own fields as held: type 0x415B, core byte 0x415C,
    /// interruptible byte 0x415D, TimeIndex 0x415E, LastTimeIndex 0x415F, Length 0x4160, delay 0x4161, and its data under
    /// 0x4162.
    #[test]
    fn subaction_write_0x00743c70_writes_the_records_fields_as_held() {
        let sub = Subaction {
            kind: paragon_core::game::commands::SUBACTION_WAIT,
            flag: true,
            interruptable: 3,
            elapsed_ms: 100,
            last_ms: 90,
            length_ms: 2000,
            delay_ms: 50,
            ints: vec![2000, 7],
            flags: vec![true, false],
            floats: vec![1.5],
            objects: vec![9],
            strings: vec!["a".into()],
            vectors: vec![paragon_core::math::Vec3::new(1.0, 2.0, 3.0)],
            quaternions: vec![[0.0, 0.0, 0.0, 1.0]],
        };
        let saved = subaction_to_saved(&sub);
        assert_eq!(
            (saved.kind, saved.flag, saved.interruptable),
            (paragon_core::game::commands::SUBACTION_WAIT, true, 3)
        );
        assert_eq!(
            (saved.elapsed_ms, saved.last_ms, saved.length_ms, saved.delay_ms),
            (100, 90, 2000, 50)
        );
        assert_eq!(saved.data.ints, [2000, 7]);
        assert_eq!(saved.data.bools, [1, 0]);
        assert_eq!(saved.data.floats, [1.5]);
        assert_eq!(saved.data.objects, [9]);
        assert_eq!(saved.data.strings, ["a"]);
        assert_eq!(saved.data.vectors, [[1.0, 2.0, 3.0]]);
        assert_eq!(saved.data.quaternions, [[0.0, 0.0, 0.0, 1.0]]);
    }

    /// `SubAction::Write` (0x00743C70) writes a move through places (0x34) with flag 0 clear and the live one kept.
    #[test]
    fn subaction_write_0x00743c70_a_saved_walk_has_flag_0_clear() {
        let sub = Subaction {
            kind: paragon_core::game::commands::SUBACTION_MOVE_POINTS,
            flags: vec![true, true],
            ..Subaction::default()
        };
        assert_eq!(subaction_to_saved(&sub).data.bools, [0, 1]);
        assert_eq!(sub.flags, [true, true]);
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

    /// One saved row put back on the hero (in the pool from the start) and read out as core holds it.
    fn load_row(e: SavedTacticEntry) -> Tactic {
        let mut world = World::default();
        let hero = world.hero();
        let saved = SavedTactics {
            entries: vec![e],
            ..SavedTactics::default()
        };
        restore_tactics(&mut world, hero, &saved);
        paragon_core::game::combat::tactics::tactics_of(&world, hero)
            .expect("the hero has a tactics object")
            .entries
            .remove(0)
    }

    /// 0x007ADD76: Enabled (0x41B9) is the row's on/off as read, off included (the ctor's on is overwritten).
    #[test]
    fn read_from_save_0x007add20_enabled_is_taken_as_read() {
        let on = load_row(SavedTacticEntry {
            enabled: true,
            ..SavedTacticEntry::default()
        });
        let off = load_row(SavedTacticEntry {
            enabled: false,
            ..SavedTacticEntry::default()
        });
        assert!(on.enabled);
        assert!(!off.enabled);
    }

    /// 0x007ADDA6: the Target byte (0x41BA) is zero-extended into the row's target type.
    #[test]
    fn read_from_save_0x007add20_target_byte_is_zero_extended() {
        let row = load_row(SavedTacticEntry {
            target: 200,
            ..SavedTacticEntry::default()
        });
        assert_eq!(row.target_type, 200);
    }

    /// 0x007ADDDA: the Condition word (0x41BB) is zero-extended, so one above 0x7FFF stays positive.
    #[test]
    fn read_from_save_0x007add20_condition_word_is_zero_extended() {
        let row = load_row(SavedTacticEntry {
            condition: 0x8001,
            ..SavedTacticEntry::default()
        });
        assert_eq!(row.condition, 0x8001);
    }

    /// Command (0x41BC) and CommandParam (0x41BD) are the row's command and parameter as read, negatives included.
    #[test]
    fn read_from_save_0x007add20_command_and_param_are_taken_as_read() {
        let row = load_row(SavedTacticEntry {
            command: 7,
            command_param: -3,
            ..SavedTacticEntry::default()
        });
        assert_eq!((row.command, row.param), (7, -3));
    }

    /// With 0x41C5 present, the item's tag (0x41C5) and resref (0x41C6) are the row's.
    #[test]
    fn read_from_save_0x007add20_item_tag_and_resref_are_taken_as_read() {
        let row = load_row(SavedTacticEntry {
            item_tag: "potion".into(),
            item_resref: "gen_im_potion".into(),
            ..SavedTacticEntry::default()
        });
        assert_eq!(row.item_tag, "potion");
        assert_eq!(row.item_resref, "gen_im_potion");
    }

    /// 0x007ADE59: where HasField(0x41C5) answers false, the JZ jumps to 0x007ADED2 past both string assignments (+0x128,
    /// +0x144), and the row keeps the ctor's empty tag and resref.
    #[test]
    fn read_from_save_0x007add20_no_item_tag_leaves_the_strings_empty() {
        let row = load_row(SavedTacticEntry::default());
        assert!(row.item_tag.is_empty());
        assert!(row.item_resref.is_empty());
    }

    /// The target (0x41B2) and condition (0x41B3) objects are the row's; -1 (the read's default, 0x007ADED5 and
    /// 0x007ADF10) and 0 (the ctor's, what a save holds) name none.
    #[test]
    fn read_from_save_0x007add20_objects_read_with_minus_1_and_0_as_none() {
        let named = load_row(SavedTacticEntry {
            target_object: 5,
            condition_object: 12,
            ..SavedTacticEntry::default()
        });
        assert_eq!((named.target_object, named.condition_object), (Some(5), Some(12)));
        let absent = load_row(SavedTacticEntry {
            target_object: u32::MAX,
            condition_object: u32::MAX,
            ..SavedTacticEntry::default()
        });
        assert_eq!((absent.target_object, absent.condition_object), (None, None));
        let none = load_row(SavedTacticEntry {
            target_object: NO_OBJECT,
            condition_object: NO_OBJECT,
            ..SavedTacticEntry::default()
        });
        assert_eq!((none.target_object, none.condition_object), (None, None));
    }

    /// CommandItem (+0xC8): the function's setters write +0x58, +0x68, +0x88, +0xA8, +0xB8, +0x128, +0x144, +0x78 and +0x98,
    /// none +0xC8, so a loaded Use Item row has the ctor's -1.
    #[test]
    fn read_from_save_0x007add20_command_item_stays_invalid() {
        let row = load_row(SavedTacticEntry {
            command: paragon_core::game::combat::tactics::TACTIC_USE_ITEM,
            item_tag: "potion".into(),
            ..SavedTacticEntry::default()
        });
        assert_eq!(row.command_item, paragon_core::scripting::value::OBJECT_INVALID);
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
        let data = paragon_core::game::combat::tactics::tactics_of(&world, hero).unwrap();
        assert_eq!(data.entries[2].condition_object, Some(12));
        assert_eq!(data.entries[2].target_object, None);
        assert!(
            !paragon_core::game::party::party_ai::party_ai(&world, hero),
            "the table's Enabled is the party AI switch"
        );
        // A creature outside the pool has none, and a save's table for it is let go.
        let stranger = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "x",
            "x",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        restore_tactics(&mut world, stranger, &saved);
        assert_eq!(tactics_of(&world, stranger), None);
    }
}
