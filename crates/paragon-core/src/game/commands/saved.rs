//! A command as a save holds it, and the script world's command made from it and back. A save keeps a command as the
//! exe's record: its type, its two bytes and its parameter block (`Command::Write` 0x007439C0 and `Command::Read`
//! 0x00744DF0, the block by `CDataArrays::WriteToSave` 0x00A5AA60 and `CDataArrays::ReadFromSave` 0x00A5BAD0, each
//! array whole and by index; DAOLib dev/script_commands/commands.md). The script world keeps a command as its
//! constructors make it ([`CommandData`]), which differs for a few kinds: a wait's milliseconds are seconds here, an
//! animation's ints are the script's arguments in their order, a move's two vectors are a [`Location`].
//!
//! What a load does with them (DAOLib dev/SAVES.md): the common object read (0x00698ED0) restores an object's commands
//! and action queue only on a saved game's load, not when an area comes back from the kept list. The restore
//! (0x00744DF0, 0x00747100) puts the queue back in order and the command under way as the current one with its
//! sub-actions raw, its start handler not called: it resumes (SAVES.md :92), and is never in the queue (:98).

use super::animation::BLEND_CODE_INSTANT;
use super::{
    ATTACK, CommandData, FLY, JUMP_TO_LOCATION, Location, MOVE_TO_LOCATION, MOVE_TO_POINTS, PLAY_ANIMATION, Subaction,
    TURN, USE_ABILITY, WAIT,
};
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

/// The first of a move through points' places among its vectors: vector 5 + i is place i (0x00673280).
const POINTS_FIRST_VECTOR: usize = 5;

impl CommandData {
    /// A command of a save as the script world keeps it. `area` is the owner's, and `facing` its own: the exe's command
    /// keeps no area, and a move that saved no orientation does not turn.
    ///
    /// A move's, a flight's and a jump's vector 1 is the location's orientation vector as the constructor copied it
    /// (`CommandMoveToLocation` 0x0066F080: `CDataArrays::SetVector(1, ..)` at 0x0066F1D2 of the location's +0x10 to
    /// +0x18), which the save writes and reads back raw: it is kept as it is ([`Location::with_vector`]), not made a
    /// facing and a vector again.
    pub fn from_saved(c: &SavedCommand, area: u32, facing: f32) -> Self {
        let d = &c.data;
        let int = |i: usize| d.ints().get(i).copied().unwrap_or(0);
        let flag = |i: usize| d.flags().get(i).is_some_and(|b| *b != 0);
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
        let kind = i32::from(c.kind);
        let mut out = Self {
            kind,
            ints: match kind {
                WAIT => Vec::new(),
                PLAY_ANIMATION => {
                    let mut ints = vec![
                        int(0),
                        int(2),
                        i32::from(flag(4)),
                        i32::from(int(7) != BLEND_CODE_INSTANT),
                    ];
                    if d.strings().first().is_some_and(|name| !name.is_empty()) {
                        // Tree changes use the extended animation layout, with the kind after next and lead.
                        ints.extend([int(4), int(5), int(1)]);
                    }
                    ints
                }
                ATTACK => vec![int(2)],
                USE_ABILITY if d.ints().is_empty() => vec![0],
                MOVE_TO_LOCATION => vec![i32::from(flag(1))],
                _ => d.ints().to_vec(),
            },
            floats: match kind {
                WAIT => vec![int(0) as f32 / crate::ai::ai_slice::MS_PER_SECOND],
                PLAY_ANIMATION => Vec::new(),
                USE_ABILITY if d.floats().is_empty() => vec![-1.0],
                _ => d.floats().to_vec(),
            },
            objects: match kind {
                JUMP_TO_LOCATION => Vec::new(),
                _ => d.objects().to_vec(),
            },
            strings: d.strings().to_vec(),
            flags: d.flags().iter().map(|b| *b != 0).collect(),
            is_static: c.is_static,
            // The record's player-issued word, field 0x4156 where the save has it (`Command::Read` 0x00744DF0, read at
            // 0x00744E6C).
            player_issued: c.player_issued,
            ..Self::default()
        };
        match kind {
            // Vector 0 the direction (0x0066E9D0).
            TURN => out.vectors = d.vectors().to_vec(),
            // A use keeps vector 0 alone. Moves and flights also keep the orientation in vector 1.
            USE_ABILITY => out.location = d.vectors().first().map(|p| at(*p, None)),
            MOVE_TO_LOCATION | FLY => {
                out.location = d.vectors().first().map(|p| at(*p, d.vectors().get(1).copied()));
            }
            // The same, and object 0 the location's area (0x00670010).
            JUMP_TO_LOCATION => {
                let area = d.objects().first().copied().unwrap_or(area);
                out.location = d.vectors().first().map(|p| Location {
                    area,
                    ..at(*p, d.vectors().get(1).copied())
                });
            }
            // Vector 5 + i the places' positions alone (0x00673280).
            MOVE_TO_POINTS => {
                out.locations = d
                    .vectors()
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

    /// Read the integers in save order without allocating a parameter block.
    pub(super) fn with_saved_ints<R>(&self, read: impl FnOnce(&[i32]) -> R) -> R {
        match self.kind {
            WAIT => {
                let seconds = self.floats.first().copied().unwrap_or(0.0);
                read(&[(seconds * crate::ai::ai_slice::MS_PER_SECOND).round() as i32])
            }
            // Ints 4 and 5 hold the explicit next animation and the lead. Int 7 holds a queued block's blend.
            PLAY_ANIMATION => {
                use super::animation::{BLOCK_BLEND_FOLLOW_ON, BLOCK_BLEND_INT};
                let blend = if self.ints.get(3) == Some(&0) {
                    BLEND_CODE_INSTANT
                } else if self.int(BLOCK_BLEND_INT) == BLOCK_BLEND_FOLLOW_ON {
                    BLOCK_BLEND_FOLLOW_ON
                } else {
                    0
                };
                read(&[
                    self.int(0),
                    self.int(TREE_KIND_INT),
                    self.int(1),
                    0,
                    self.int(4),
                    self.int(5),
                    0,
                    blend,
                ])
            }
            ATTACK => read(&[0, 0, self.int(0)]),
            USE_ABILITY if self.ints.is_empty() => read(&[0]),
            MOVE_TO_LOCATION | FLY | JUMP_TO_LOCATION => read(&[]),
            _ => read(&self.ints),
        }
    }

    pub(super) fn saved_floats(&self) -> &[f32] {
        match self.kind {
            WAIT | PLAY_ANIMATION => &[],
            USE_ABILITY if self.floats.is_empty() => &[-1.0],
            _ => &self.floats,
        }
    }

    /// The command as a save keeps it: the exe's layout, which [`Self::from_saved`] reads back.
    ///
    /// A place's vector 1 is its orientation vector as the location holds it ([`Location::vector`]: the vector kept,
    /// else the flat unit direction of its facing). A place with no orientation at all (the empty vector of
    /// [`Location::unoriented`]: a click's move, which `QueueMoveToLocation` 0x0069EF30 builds with vector 0 alone)
    /// writes none.
    pub fn to_saved(&self) -> SavedCommand {
        let place = |l: Location| {
            let toward = (l.orientation != Some(Vec3::ZERO)).then(|| l.vector());
            std::iter::once(l.position).chain(toward)
        };
        SavedCommand {
            kind: self.kind as u8,
            is_static: self.is_static,
            player_issued: self.player_issued,
            data: DataArrays::from(Lists {
                ints: self.with_saved_ints(<[i32]>::to_vec),
                floats: self.saved_floats().to_vec(),
                flags: if self.kind == PLAY_ANIMATION {
                    vec![0, 0, 0, 0, i32::from(self.int(2) != 0)]
                } else {
                    self.flags.iter().map(|b| i32::from(*b)).collect()
                },
                objects: match self.kind {
                    JUMP_TO_LOCATION => self.location.iter().map(|l| l.area).collect(),
                    _ => self.objects.clone(),
                },
                strings: self.strings.clone(),
                vectors: match self.kind {
                    TURN => self.vectors.clone(),
                    USE_ABILITY => vec![self.location.map_or(Vec3::ZERO, |l| l.position)],
                    MOVE_TO_LOCATION | FLY | JUMP_TO_LOCATION => {
                        self.location.map_or_else(Vec::new, |l| place(l).collect())
                    }
                    MOVE_TO_POINTS => std::iter::repeat_n(Vec3::ZERO, POINTS_FIRST_VECTOR)
                        .chain(self.locations.iter().map(|l| l.position))
                        .collect(),
                    _ => Vec::new(),
                },
                ..Lists::default()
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
    /// [`World::restore_commands`] (0x00744DF0, 0x00747100; DAOLib dev/SAVES.md :92); a move that saved no orientation
    /// takes the object's own facing.
    pub fn load_commands(
        &mut self,
        object: u32,
        current: Option<&SavedCommand>,
        queued: &[SavedCommand],
        subactions: Option<Vec<Subaction>>,
    ) {
        let Some(o) = self.place(object) else { return };
        let (area, facing) = (o.area, o.facing());
        if current.is_none() && queued.is_empty() {
            return;
        }
        self.restore_command_queue(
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
