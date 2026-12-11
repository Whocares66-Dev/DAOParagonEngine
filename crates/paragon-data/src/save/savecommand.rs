//! The commands and tactics of a save and of the script world (issue #20). The rule of a command's record (what each
//! kind keeps where in the exe's parameter block, and what a load and a save make of a queue) is core's
//! (`paragon_core::game::commands::saved`); here the shim's records are copied into core's plain ones and back, and the
//! tactics' rows likewise.

use paragon_core::ai::tactics::party_tactics::PartyTactics;
use paragon_core::ai::tactics::saved::{TacticRowRecord, TacticsRecord};
use paragon_core::game::data_arrays::Lists;
use paragon_core::{
    game::commands::{CommandData, Subaction},
    world::World,
};
use paragon_formats::save::{DataArrays, SavedCommand, SavedSubaction, SavedTacticEntry, SavedTactics};

/// The shim's record as core's.
fn record(c: &SavedCommand) -> paragon_core::game::commands::saved::SavedCommand {
    paragon_core::game::commands::saved::SavedCommand {
        kind: c.kind,
        is_static: c.is_static,
        player_issued: c.player_issued,
        data: crate::saved_effects::core_arrays(&c.data),
    }
}

/// Core's record as the shim's.
fn saved(c: paragon_core::game::commands::saved::SavedCommand) -> SavedCommand {
    SavedCommand {
        kind: c.kind,
        is_static: c.is_static,
        player_issued: c.player_issued,
        data: saved_arrays(c.data),
    }
}

fn saved_arrays(data: paragon_core::game::data_arrays::DataArrays) -> DataArrays {
    let lists = Lists::from(data);
    DataArrays {
        ints: lists.ints,
        floats: lists.floats,
        bools: lists.flags,
        objects: lists.objects,
        strings: lists.strings,
        vectors: lists
            .vectors
            .into_iter()
            .map(paragon_core::math::Vec3::to_array)
            .collect(),
        quaternions: lists
            .quaternions
            .into_iter()
            .map(paragon_core::math::Quat::to_array)
            .collect(),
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

pub fn subaction_from_saved(s: &SavedSubaction) -> Subaction {
    Subaction {
        kind: s.kind,
        flag: s.flag,
        interruptable: s.interruptable,
        elapsed_ms: s.elapsed_ms,
        last_ms: s.last_ms,
        length_ms: s.length_ms,
        delay_ms: s.delay_ms,
        data: crate::saved_effects::core_arrays(&s.data),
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
    let Some(place) = world.place(object) else { return };
    if current.is_none() && queued.is_empty() {
        return;
    }
    let (area, facing) = (place.area, place.facing());
    let decode = |c| command_from_saved(c, area, facing);
    world.restore_commands(
        object,
        current.map(decode),
        queued.iter().map(decode).collect(),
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
        subs.map(|l| l.into_iter().map(subaction_to_saved).collect()),
    )
}

fn subaction_to_saved(s: Subaction) -> SavedSubaction {
    let bools = paragon_core::game::carry_out::saved_subaction_flags(s.kind, s.data.flags());
    SavedSubaction {
        kind: s.kind,
        flag: s.flag,
        interruptable: s.interruptable,
        elapsed_ms: s.elapsed_ms,
        last_ms: s.last_ms,
        length_ms: s.length_ms,
        delay_ms: s.delay_ms,
        data: DataArrays {
            bools,
            ..saved_arrays(s.data)
        },
    }
}

/// A saved row as the file's struct holds it (`PTE1`), field for field.
fn row_record(e: &SavedTacticEntry) -> TacticRowRecord {
    TacticRowRecord {
        enabled: e.enabled,
        target: e.target,
        condition: e.condition,
        command: e.command,
        command_param: e.command_param,
        item_tag: e.item_tag.clone(),
        item_resref: e.item_resref.clone(),
        target_follower: e.target_object,
        condition_follower: e.condition_object,
    }
}

fn saved_row(r: TacticRowRecord) -> SavedTacticEntry {
    SavedTacticEntry {
        target_object: r.target_follower,
        condition_object: r.condition_follower,
        enabled: r.enabled,
        target: r.target,
        condition: r.condition,
        command: r.command,
        command_param: r.command_param,
        item_tag: r.item_tag,
        item_resref: r.item_resref,
    }
}

/// A creature's saved tactics put back (`CCCreature::LoadFromStruct` 0x006BE980 makes the object where the save has
/// one).
pub fn restore_tactics(world: &mut World, object: u32, saved: &SavedTactics) {
    let record = TacticsRecord {
        party_ai: saved.enabled,
        edited: saved.dirty,
        preset_kind: saved.preset_type,
        preset_index: saved.preset_index,
        preset_ids: saved.preset_list.clone(),
        custom_slots: saved
            .custom
            .iter()
            .map(|slot| slot.iter().map(row_record).collect())
            .collect(),
        rows: saved.entries.iter().map(row_record).collect(),
    };
    PartyTactics::restore(world, object, &record);
}

/// A creature's tactics as a save keeps them; none for a creature that has none.
pub fn tactics_of(world: &World, object: u32) -> Option<SavedTactics> {
    let r = PartyTactics::of(world, object)?.record();
    Some(SavedTactics {
        enabled: r.party_ai,
        dirty: r.edited,
        preset_type: r.preset_kind,
        preset_index: r.preset_index,
        entries: r.rows.into_iter().map(saved_row).collect(),
        preset_list: r.preset_ids,
        custom: r
            .custom_slots
            .into_iter()
            .map(|slot| slot.into_iter().map(saved_row).collect())
            .collect(),
    })
}

/// The sub-actions a save takes of an object's command under way where the list alone does not say them: an
/// ExecuteEffect's pose, made of the effect shown (`executing_effect_subactions`); every other command's are its
/// list's.
pub fn live_of(
    world: &bevy_ecs::world::World,
) -> impl Fn(u32, &CommandData) -> Option<Vec<paragon_core::game::commands::Subaction>> + '_ {
    let script = world
        .contains_resource::<paragon_core::world::state::object_table::Objects>()
        .then(|| paragon_core::world::World::from_ecs(world));
    move |object, command| {
        if command.kind != paragon_core::game::commands::EXECUTE_EFFECT {
            return None;
        }
        paragon_core::game::effects::animation::executing_effect_subactions(script?, object) // 0x00743C70, the save's write of the sub-action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shim's record and core's are the same arrays under two names: one made the other and back is itself, its
    /// When a save's command is loaded and saved again, the save shall immediately hold its block's quaternion list as
    /// the record held it: `Command::Read` (0x00744DF0) reads the block whole and `Command::Write` (0x007439C0) writes
    /// it whole (`CDataArrays::WriteToSave` 0x00A5AA60 at 0x007439C0's call, its list 0x4107).
    #[test]
    fn a_commands_quaternions_go_through_a_load_and_a_save_as_held() {
        let original = SavedCommand {
            kind: 20,
            data: DataArrays {
                quaternions: vec![[0.0, 0.0, 0.5, 0.5]],
                ..DataArrays::default()
            },
            ..SavedCommand::default()
        };
        assert_eq!(saved(record(&original)).data.quaternions, original.data.quaternions);
    }

    /// When a save's sub-action is loaded and saved again, the save shall immediately hold its flags as the record held
    /// them, each the flag's word: `CDataArrays::ReadFromSave` (0x00A5BAD0) reads each byte of the list 0x4103 into a
    /// word and `CDataArrays::WriteToSave` (0x00A5AA60) writes each word's low byte back (`SubAction::Write`
    /// 0x00743C70).
    #[test]
    fn a_sub_actions_flags_go_through_a_load_and_a_save_as_held() {
        let saved = SavedSubaction {
            kind: paragon_core::game::commands::SUBACTION_WAIT,
            data: DataArrays {
                bools: vec![2, 0, 1],
                ..DataArrays::default()
            },
            ..SavedSubaction::default()
        };
        let sub = subaction_from_saved(&saved);
        assert_eq!(sub.data.flags(), [2, 0, 1]);
        assert_eq!(subaction_to_saved(sub).data.bools, [2, 0, 1]);
    }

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
    /// interruptible byte 0x415D, TimeIndex 0x415E, LastTimeIndex 0x415F, Length 0x4160, delay 0x4161, and its data
    /// under 0x4162.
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
            data: paragon_core::game::data_arrays::Lists {
                ints: vec![2000, 7],
                flags: [true, false].map(i32::from).to_vec(),
                floats: vec![1.5],
                objects: vec![9],
                strings: vec!["a".into()],
                vectors: vec![paragon_core::math::Vec3::new(1.0, 2.0, 3.0)],
                quaternions: vec![paragon_core::math::Quat::from_array([0.0, 0.0, 0.0, 1.0])],
            }
            .into(),
        };
        let saved = subaction_to_saved(sub);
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
            data: paragon_core::game::data_arrays::Lists {
                flags: [true, true].map(i32::from).to_vec(),
                ..paragon_core::game::data_arrays::Lists::default()
            }
            .into(),
            ..Subaction::default()
        };
        assert_eq!(subaction_to_saved(sub.clone()).data.bools, [0, 1]);
        assert_eq!(
            sub.data.flags().iter().map(|f| *f != 0).collect::<Vec<_>>(),
            [true, true]
        );
    }

    /// A save's tactics table read onto a creature and written back is the same table, each follower word as stored (0,
    /// a member's id, 0xFFFFFFFF), the AI switch, the preset and the custom slots included; a creature the save gives a
    /// table to has tactics even outside the pool (`EnsurePartyTactics` 0x006A9030 at 0x006BECBF).
    #[test]
    fn a_saved_tactics_table_comes_back_as_it_was_read() {
        let mut world = World::default();
        let entry = |command, target_object| SavedTacticEntry {
            target_object,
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
            dirty: true,
            preset_type: 2,
            preset_index: 1,
            entries: vec![entry(5, 0), entry(6, u32::MAX), entry(7, 40)],
            preset_list: vec![4, 9],
            custom: vec![vec![entry(1, u32::MAX)], Vec::new(), Vec::new()],
        };
        let stranger = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "x",
            "x",
            paragon_core::scripting::value::OBJECT_INVALID,
            paragon_core::math::Vec3::ZERO,
        );
        restore_tactics(&mut world, stranger, &saved);
        assert_eq!(tactics_of(&world, stranger), Some(saved));
    }
}
