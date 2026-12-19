//! A command as a save holds it, and the script world's command made from it and back. A save keeps a command as the
//! exe's record: its type, its two bytes and its parameter block (`Command::Write` 0x007439C0 and `Command::Read`
//! 0x00744DF0, the block by `CDataArrays::WriteToSave` 0x00A5AA60 and `CDataArrays::ReadFromSave` 0x00A5BAD0, each
//! array whole and by index; DAOLib dev/script_commands/commands.md). The script world keeps a command as its
//! constructors make it ([`CommandData`]), which differs for a few kinds: an animation's ints are the script's
//! arguments in their order. Its objects, vectors and quaternions are the block's as they are.
//!
//! What a load does with them (DAOLib dev/SAVES.md): the common object read (0x00698ED0) restores an object's commands
//! and action queue only on a saved game's load, not when an area comes back from the kept list. The restore
//! (0x00744DF0, 0x00747100) puts the queue back in order and the command under way as the current one with its
//! sub-actions raw, its start handler not called: it resumes (SAVES.md :92), and is never in the queue (:98).

use super::animation::{BLEND_CODE_INSTANT, BLOCK_BLEND_FOLLOW_ON, PlayingAnimation};
use super::{ATTACK, CommandData, FLY, JUMP_TO_LOCATION, PLAY_ANIMATION, Subaction, USE_ABILITY};
use crate::game::combat::modal::TREE_KIND_INT;
use crate::game::data_arrays::{DataArrays, Lists};
use crate::math::Vec3;
use crate::world::World;

/// A command of an object's queue, or the one it has under way, as a save holds it (`CMD1`): commands.gda's row, the
/// static byte (0x4154), the player-issued word (0x4156, where the save has it) and the parameter block (0x4155).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedCommand {
    pub kind: u8,
    pub is_static: bool,
    pub player_issued: bool,
    pub data: DataArrays,
}

impl CommandData {
    /// A command of a save as the script world keeps it. Its objects and vectors are the block's as they are: a move's,
    /// a flight's and a jump's vector 1 the orientation vector the constructor copied (`CommandMoveToLocation`
    /// 0x0066F080: `CDataArrays::SetVector(1, ..)` at 0x0066F1D2), which the save writes and reads back raw, and none
    /// where the move had none ([`CommandData::location`]); a jump's object 0 its area (0x00670010).
    pub fn from_saved(c: &SavedCommand) -> Self {
        // The block taken apart once: each list is the command's as it is, but for the ints and floats a kind keeps
        // its own way.
        let Lists {
            ints: saved_ints,
            floats,
            flags,
            objects,
            strings,
            vectors,
            quaternions,
        } = c.data.to_lists();
        let kind = i32::from(c.kind);
        let ints = match kind {
            PLAY_ANIMATION => {
                let int = |i: usize| saved_ints.get(i).copied().unwrap_or(0);
                let mut ints = vec![
                    int(0),
                    int(2),
                    i32::from(flags.get(4).is_some_and(|b| *b != 0)),
                    i32::from(int(7) != BLEND_CODE_INSTANT),
                ];
                let follow_on = int(7) == BLOCK_BLEND_FOLLOW_ON;
                let extended = follow_on
                    || int(4) != 0
                    || int(5) != 0
                    || int(1) != 0
                    || strings.first().is_some_and(|name| !name.is_empty());
                if extended {
                    // Preserve explicit next (int 4), lead time (int 5), tree kind (int 1),
                    // and follow-on blend (int 7 == 1).
                    ints.extend([int(4), int(5), int(1)]);
                    if follow_on {
                        ints.push(BLOCK_BLEND_FOLLOW_ON);
                    }
                }
                ints
            }
            ATTACK => vec![saved_ints.get(2).copied().unwrap_or(0)],
            USE_ABILITY if saved_ints.is_empty() => vec![0],
            _ => saved_ints,
        };
        Self {
            kind,
            ints,
            floats: match kind {
                USE_ABILITY if floats.is_empty() => vec![-1.0],
                _ => floats,
            },
            objects,
            strings,
            flags: flags.iter().map(|b| *b != 0).collect(),
            is_static: c.is_static,
            // The record's player-issued word, field 0x4156 where the save has it (`Command::Read` 0x00744DF0, read at
            // 0x00744E6C).
            player_issued: c.player_issued,
            vectors,
            // `CDataArrays::ReadFromSave` (0x00A5BAD0) reads the quaternion list with the rest of the block.
            quaternions,
            ..Self::default()
        }
    }

    /// Read the integers in save order without allocating a parameter block.
    pub(super) fn with_saved_ints<R>(&self, read: impl FnOnce(&[i32]) -> R) -> R {
        match self.kind {
            PLAY_ANIMATION => read(&PlayingAnimation::new(self).saved_ints(self.int(TREE_KIND_INT))),
            ATTACK => read(&[0, 0, self.int(0)]),
            USE_ABILITY if self.ints.is_empty() => read(&[0]),
            FLY | JUMP_TO_LOCATION => read(&[]),
            _ => read(&self.ints),
        }
    }

    pub(super) fn saved_floats(&self) -> &[f32] {
        match self.kind {
            USE_ABILITY if self.floats.is_empty() => &[-1.0],
            _ => &self.floats,
        }
    }

    /// The command as a save keeps it: the exe's layout, which [`Self::from_saved`] reads back. Its objects and vectors
    /// are written as they are: a move's vector 1 where it has one (none for a click's, which `QueueMoveToLocation`
    /// 0x0069EF30 builds with vector 0 alone), a zero one too.
    pub fn to_saved(&self) -> SavedCommand {
        SavedCommand {
            kind: self.kind as u8,
            is_static: self.is_static,
            player_issued: self.player_issued,
            data: DataArrays::from(Lists {
                ints: self.with_saved_ints(<[i32]>::to_vec),
                floats: self.saved_floats().to_vec(),
                flags: if self.kind == PLAY_ANIMATION {
                    let mut flags: Vec<i32> = self.flags.iter().map(|b| i32::from(*b)).collect();
                    if flags.len() < 5 {
                        flags.resize(5, 0);
                    }
                    flags[4] = i32::from(self.int(2) != 0);
                    flags
                } else {
                    self.flags.iter().map(|b| i32::from(*b)).collect()
                },
                objects: self.objects.clone(),
                strings: self.strings.clone(),
                // `COMMANDUSEABILITY` (0x006701B0) always sets vector 0, the point (0x00670315): a use made with none
                // (an item's, `explore_actions`) writes the zero vector.
                vectors: match self.kind {
                    USE_ABILITY if self.vectors.is_empty() => vec![Vec3::ZERO],
                    _ => self.vectors.clone(),
                },
                // `CDataArrays::WriteToSave` (0x00A5AA60) writes the quaternion list with the rest of the block.
                quaternions: self.quaternions.clone(),
            }),
        }
    }
}

/// The sub-actions of an object's command under way, as the host can say them now.
pub type LiveSubactions<'a> = &'a dyn Fn(u32, &CommandData) -> Option<Vec<Subaction>>;

impl World {
    /// An object's saved commands put back (a saved game's load): the queue in order, and the command under way as the
    /// current one with its saved sub-actions (`subactions` none where the save has no list: it stays current with an
    /// empty list, which its first step ends, as 0x00747199 reads the two apart). The restore itself is
    /// [`World::restore_commands`] (0x00744DF0, 0x00747100; DAOLib dev/SAVES.md :92).
    pub fn load_commands(
        &mut self,
        object: u32,
        current: Option<&SavedCommand>,
        queued: &[SavedCommand],
        subactions: Option<Vec<Subaction>>,
    ) {
        if self.place(object).is_none() || (current.is_none() && queued.is_empty()) {
            return;
        }
        self.restore_command_queue(
            object,
            current.map(CommandData::from_saved),
            queued.iter().map(CommandData::from_saved).collect(),
            subactions,
        );
    }

    /// An object's commands as a save keeps them: its queue, the command under way and that command's sub-actions
    /// (`SubAction::Write` 0x00743C70, from `CCObject::SaveToStruct` 0x00697EE0, which writes the action queue whole).
    /// The sub-actions are an empty list for a command all done (it ends with success on a load), those the body gives
    /// for an ExecuteEffect's pose (`live`), else
    /// the list as it is ([`crate::game::carry_out::SubActionList::saved`]): the command under way always comes back
    /// under way.
    pub fn saved_commands(
        &self,
        object: u32,
        live: LiveSubactions<'_>,
    ) -> (Vec<SavedCommand>, Option<SavedCommand>, Option<Vec<Subaction>>) {
        let Some(o) = self.orders(object) else {
            return (Vec::new(), None, None);
        };
        let queue: Vec<SavedCommand> = o.commands.iter().map(CommandData::to_saved).collect();
        let Some(current) = o.current.as_ref() else {
            return (queue, None, None);
        };
        let subs = if o.sub_actions.is_empty() {
            Vec::new()
        } else {
            live(object, current).unwrap_or_else(|| o.sub_actions.saved(current))
        };
        (queue, Some(current.to_saved()), Some(subs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::commands::animation::block_ints;

    /// Saved queued `PLAY_ANIMATION` commands must round-trip explicit next (int 4), lead time (int 5), tree kind
    /// (int 1), follow-on blend (int 7 == 1), and extra flags (e.g. flag 3 cut and flag 7 uninterruptible).
    #[test]
    fn play_animation_saved_round_trips_extended_ints_and_flags() {
        // Idle twitch style: int 5 (lead) = 400 ms, empty string.
        let saved_lead = SavedCommand {
            kind: PLAY_ANIMATION as u8,
            data: DataArrays::from(Lists {
                ints: vec![640, 0, -1, 0, 120, 400, 0, 0],
                flags: vec![0, 0, 0, 1, 1, 0, 0, 1],
                ..Lists::default()
            }),
            ..SavedCommand::default()
        };
        let loaded = CommandData::from_saved(&saved_lead);
        let play = PlayingAnimation::new(&loaded);
        assert_eq!(play.lead(), 400);
        let resaved = loaded.to_saved();
        assert_eq!(resaved.data.ints(), [640, 0, -1, 0, 120, 400, 0, 0]);
        assert_eq!(resaved.data.flags(), [0, 0, 0, 1, 1, 0, 0, 1]);

        // Block follow-on blend (int 7 == BLOCK_BLEND_FOLLOW_ON == 1).
        let block = CommandData {
            kind: PLAY_ANIMATION,
            ints: block_ints(181, 1, BLOCK_BLEND_FOLLOW_ON),
            flags: vec![false, false, false, true, false, false, false, true],
            ..CommandData::default()
        };
        let saved_block = block.to_saved();
        assert_eq!(saved_block.data.ints(), [181, 1, 0, 0, 0, 0, 0, BLOCK_BLEND_FOLLOW_ON]);
        assert_eq!(saved_block.data.flags(), [0, 0, 0, 1, 0, 0, 0, 1]);
        let round_tripped = CommandData::from_saved(&saved_block).to_saved();
        assert_eq!(round_tripped, saved_block);
    }

    /// `Command::Read` (0x00744DF0) and `Command::Write` (0x007439C0) hand the whole parameter block to
    /// `CDataArrays::ReadFromSave` (0x00A5BAD0) and `WriteToSave` (0x00A5AA60), whose seventh list is the quaternions:
    /// a saved command's come back in a load and go out again in the next save, in their order and component for
    /// component (a negative zero kept), whatever the command's kind does with its ints.
    #[test]
    fn a_saved_commands_quaternions_survive_a_load_and_the_next_save() {
        use crate::game::commands::WAIT;
        use crate::math::Quat;
        let quaternions = vec![
            Quat::from_array([0.0, -0.0, 0.5, 0.5]),
            Quat::from_array([0.0, 0.0, 0.0, 1.0]),
        ];
        for kind in [WAIT, PLAY_ANIMATION, ATTACK, USE_ABILITY, FLY] {
            let saved = SavedCommand {
                kind: kind as u8,
                data: DataArrays::from(Lists {
                    quaternions: quaternions.clone(),
                    ..Lists::default()
                }),
                ..SavedCommand::default()
            };
            let loaded = CommandData::from_saved(&saved);
            assert_eq!(loaded.quaternions, quaternions, "kind {kind}: loaded");
            let resaved = loaded.to_saved().data.to_lists().quaternions;
            assert_eq!(resaved, quaternions, "kind {kind}: saved again");
            assert_eq!(
                resaved[0].y.to_bits(),
                (-0.0_f32).to_bits(),
                "kind {kind}: the sign of a zero"
            );
        }
        // A command made in play has none, and writes none.
        let made = crate::game::commands::command_wait(1.0);
        assert!(made.quaternions.is_empty());
        assert!(made.to_saved().data.to_lists().quaternions.is_empty());
    }
}
