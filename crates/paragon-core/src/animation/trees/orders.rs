use crate::world::World;
use crate::world::properties::TreeOrder;

/// What `ApplyAnimationTree` (`CCCreature`, 0x006B5B30) does with a tree name and its kind (`ApplyAnimationTree`'s
/// fields: kind 0 adds the tree, kind 1 adds it and puts it first, kind 2 removes it; any other kind does nothing but
/// the look-at clips' restart). An empty name does nothing at all (0x006B5B3E: the name's length at +0x14 is tested
/// first).
///
/// - Kinds 0 and 1 call the animation set's slot 0x8C, `AnimBase::AddTree` (0x00A61B10, `(name, 0xF)`: the name's
///   `.anb`, `.cub` or `.dlb` cut off, pushed last unless the list already has it), and kind 1 then
///   `MoveTreeToPosition(name, 0)` (0x00A60810).
/// - Kind 2 reads the playing animation's root tree before the tree is gone (`GetClipRootTreeName` 0x00A5F440 over
///   `FindTreeNameForClip` 0x00A5E730: the first tree of the list that has the clip), calls slot 0x94,
///   `AnimBase::RemoveTree` (0x00A62030), and if the playing clip's root tree is the name asked (its `.anb` cut off,
///   compared with case: 0x006B5C38), plays it again with `CCCreature::Play` (slot 0xB0, 0x006AA7E0) at speed 1.0 and
///   blend -2.0 (0x00AFF63C), the same animation if it loops, else animation 1, the pause. That is asked whether or not
///   the set held the tree.
pub const APPLY: i32 = 0;
pub const APPLY_FIRST: i32 = 1;
pub const REMOVE: i32 = 2;

/// Whether `CCCreature::ApplyAnimationTree` (0x006B5B30) begins the look-at's part clips again (`GetLookAt` 0x0069E9D0,
/// then `LookAt::StartPartClips` 0x006C9EF0, CALL at 0x006B5CD8): after every kind, one that is none of the three too
/// (0x006B5B8D jumps to it), given a name; an empty name skips the whole function (0x006B5B6F).
pub fn apply_animation_tree_restarts_look_at(name: &str) -> bool {
    !name.is_empty()
}

impl World {
    /// `CCCreature::ApplyAnimationTree` (0x006B5B30) asked of `creature`: the order handed to the host (its
    /// `CreatureData::tree_orders`), and with `temporary` (its fourth argument) a name added by kind 0 or 1 is kept in
    /// the creature's temporary list (`FUN_0054b380` at the end of that branch), which
    /// [`Self::remove_temporary_animation_trees`] takes off again. An empty name does nothing (0x006B5B3E).
    pub fn apply_animation_tree(&mut self, creature: u32, kind: i32, name: &str, temporary: bool) {
        if name.is_empty() {
            return;
        }
        let Some(c) = self.creature_mut(creature) else { return };
        c.tree_orders.push(TreeOrder::Apply {
            kind,
            name: name.to_owned(),
        });
        if temporary
            && matches!(kind, APPLY | APPLY_FIRST)
            && !c.temporary_trees.iter().any(|existing| existing == name)
        {
            c.temporary_trees.push(name.to_owned());
        }
    }

    /// `CCCreature::RemoveTemporaryAnimationTrees` (0x006B5D00): each tree of the temporary list (+0xCA0) removed, in
    /// the list's order (`ApplyAnimationTree(2, name, 0)`), and the list cleared.
    pub fn remove_temporary_animation_trees(&mut self, creature: u32) {
        let Some(c) = self.creature_mut(creature) else { return };
        c.tree_orders.extend(
            c.temporary_trees
                .drain(..)
                .filter(|name| !name.is_empty())
                .map(|name| TreeOrder::Apply { kind: REMOVE, name }),
        );
    }
}
