//! A creature's animation trees, in the order the animation set searches them, and the tree-name facade over them
//! (#368, from the readings of `AnimBase` and `GraphicsStructures::Object`; DAOLib dev/ANIMATION.md).
//!
//! - **The order is the priority.** `AnimBase` keeps its trees' names in a list (+0x64) and finds a node (`GetNodeById`,
//!   0x00A5E3F0, and `HasAnimation`'s test, 0x00A5E390) in the first tree, from index 0, that has it. `MoveTree`
//!   (0x00A60810) takes a name (its `.anb` cut off, then found with case) and a position: 0 puts it first, `0x7FFFFFFF`
//!   last (the combat set's mark: lowest, not highest), any other the index; a name the list lacks, or one already where
//!   it is asked to be, does nothing (0x00A608D4, 0x00A608E9, 0x00A60907, 0x00A60923).
//! - **The facade** (`Object` slots 9 to 32, 0x00546EB0 to 0x00547FC0) takes a tree name and a node name. A tree name is
//!   found without case. An empty one asks each tree in order and takes the first that says yes, for `HasNode`, the `Is*`
//!   queries and `GetClipLength` ([`TreeSet::ask`]); the setters and the getters need a named tree, and answer false,
//!   time 0.0, weight 0.0, flags 0 or length -1.0 without one (0x00546F93, 0x005471FE, 0x00547210): no setter or getter
//!   is ported, for none of the per-node weights, speeds and seeks is Paragon's (Bevy's graph holds them; #385).

use crate::TABLE_APPEARANCE;
use crate::world::game::Data;

/// What `ApplyAnimationTree` (`CCCreature`, 0x006B5B30) does with a tree name and its kind (`ApplyAnimationTree`'s fields: kind 0 adds the
/// tree, kind 1 adds it and puts it first, kind 2 removes it; any other kind does nothing but the look-at clips' restart).
/// An empty name does nothing at all (0x006B5B3E: the name's length at +0x14 is tested first).
///
/// - Kinds 0 and 1 call the animation set's slot 0x8C, `AnimBase::AddTree` (0x00A61B10, `(name, 0xF)`: the name's `.anb`, `.cub` or
///   `.dlb` cut off, pushed last unless the list already has it), and kind 1 then `MoveTreeToPosition(name, 0)` (0x00A60810).
/// - Kind 2 reads the playing animation's root tree before the tree is gone (`GetClipRootTreeName` 0x00A5F440 over
///   `FindTreeNameForClip` 0x00A5E730: the first tree of the list that has the clip), calls slot 0x94, `AnimBase::RemoveTree`
///   (0x00A62030), and if the playing clip's root tree is the name asked (its `.anb` cut off, compared with case: 0x006B5C38),
///   plays it again with `CCCreature::Play` (slot 0xB0, 0x006AA7E0) at speed 1.0 and blend -2.0 (0x00AFF63C), the same animation
///   if it loops, else animation 1, the pause. That is asked whether or not the set held the tree.
pub const APPLY: i32 = 0;
pub const APPLY_FIRST: i32 = 1;
pub const REMOVE: i32 = 2;

/// Whether `CCCreature::ApplyAnimationTree` (0x006B5B30) begins the look-at's part clips again (`GetLookAt` 0x0069E9D0, then
/// `LookAt::StartPartClips` 0x006C9EF0, CALL at 0x006B5CD8): after every kind, one that is none of the three too (0x006B5B8D
/// jumps to it), given a name; an empty name skips the whole function (0x006B5B6F).
pub fn apply_animation_tree_restarts_look_at(name: &str) -> bool {
    !name.is_empty()
}

impl crate::world::World {
    /// `CCCreature::ApplyAnimationTree` (0x006B5B30) asked of `creature`: the order handed to the host (its
    /// `CreatureData::tree_orders`), and with `temporary` (its fourth argument) a name added by kind 0 or 1 is kept in the
    /// creature's temporary list (`FUN_0054b380` at the end of that branch), which
    /// [`Self::remove_temporary_animation_trees`] takes off again. An empty name does nothing (0x006B5B3E).
    pub fn apply_animation_tree(&mut self, creature: u32, kind: i32, name: &str, temporary: bool) {
        if name.is_empty() {
            return;
        }
        let Some(o) = self.get_mut(creature) else { return };
        o.creature.tree_orders.push(crate::world::properties::TreeOrder::Apply {
            kind,
            name: name.to_owned(),
        });
        if temporary && matches!(kind, APPLY | APPLY_FIRST) {
            o.creature.temporary_trees.push(name.to_owned());
        }
    }

    /// `CCCreature::RemoveTemporaryAnimationTrees` (0x006B5D00): each tree of the temporary list (+0xCA0) removed, in the list's
    /// order (`ApplyAnimationTree(2, name, 0)`), and the list cleared.
    pub fn remove_temporary_animation_trees(&mut self, creature: u32) {
        let Some(o) = self.get_mut(creature) else { return };
        let names = std::mem::take(&mut o.creature.temporary_trees);
        for name in names {
            self.apply_animation_tree(creature, REMOVE, &name, false);
        }
    }
}

/// The animation playing when a tree is removed: its row, whether it loops (`IsAnimationLooping`), and whether a tree has a
/// node for it (the root tree is the first of the set that has).
pub struct Playing<'a> {
    pub row: i32,
    pub loops: bool,
    pub has: &'a dyn Fn(&str, i32) -> bool,
}

/// The row `ApplyAnimationTree` plays again, if it does.
pub type Replay = Option<i32>;

/// Where `MoveTree` puts a tree last (0x00A608E1): the lowest priority.
pub const LAST: i32 = i32::MAX;

/// The bit of a tree node's flags that makes its clip play once (the `.anb`'s field 4027, the byte at +8 of the node's
/// 0x1C-byte record that `ModelAnimationTree::IsLooping` 0x00813CA0 reads at 0x00813CD2 and complements at 0x00813CDA).
pub const NODE_PLAYS_ONCE: u32 = 1;

/// `Animation::ModelAnimationTree::IsLooping` (0x00813CA0): given the flags of the node `FindNode` (slot 0x70,
/// 0x00813720) found for a clip, or none where the tree has no such node (-1, the JZ at 0x00813CBA), whether the clip
/// loops: its [`NODE_PLAYS_ONCE`] bit clear. `None` for no node: the exe then answers false and leaves its `looping`
/// out-parameter as its caller set it.
pub fn is_looping(node_flags: Option<u32>) -> Option<bool> {
    node_flags.map(|flags| flags & NODE_PLAYS_ONCE == 0)
}

/// The length `Animation::ModelAnimationTree::GetClipLength` (0x00813E60) answers for a node its tree lacks, in seconds:
/// the float at 0x00AE2E00 it stores before it looks (0x00813E61), and returns untouched when `FindNode` answers -1
/// (the JZ at 0x00813E82). Times 1000 it is [`crate::game::cast::MISSING_NODE_MS`].
pub const NO_CLIP_LENGTH: f32 = -1.0;

/// `Animation::ModelAnimationTree::GetClipLength` (0x00813E60): the length in seconds of the clip a tree plays for a
/// node. `entry_length` is what the entry of the node `FindNode` (slot 0x70, 0x00813720) found answers for its clip
/// (`Entry::GetClipLength` 0x00811CE0, the call at 0x00813EB1: the loaded clip's seconds), or none where the tree has
/// no such node (-1, the JZ at 0x00813E82): then [`NO_CLIP_LENGTH`].
///
/// Not ported, for shipped play reaches none of them: a node index with no entry array (0x00813E89) or at or past its
/// count (0x00813EA3), which ask the array's default entry instead (0x00C31A1C, 0x00813EC9; the index is
/// `FindEntryIndex`'s, 0x00812320, over the same tree's entries, built one per node by `Entry::Entry` 0x0054E7E0), and
/// a null entry address (0x00813EAF; the base was tested at 0x00813E87).
pub fn model_animation_tree_get_clip_length(entry_length: Option<f32>) -> f32 {
    entry_length.unwrap_or(NO_CLIP_LENGTH)
}

/// `Animation::ModelAnimationTree::IsAdditive` (0x00813EE0): whether the clip a tree plays for a node adds to what plays.
/// `entry_clip` is the entry of the node `FindNode` (slot 0x70, 0x00813720) found, as its clip's AnimationIsAdditive
/// (4011, the loaded `ModelAnimation`'s byte at +0x2D, read at 0x00813F3E), or `Some(None)` where the entry holds no clip
/// (its pointer 0, the JZ at 0x00813F2E: false, written at 0x00813F5C); none where the tree has no such node (-1, the JZ
/// at 0x00813EFA). `None` for no node: the exe then answers false and leaves its `out` byte as its caller set it; for a
/// found node it answers true with `out` the flag.
///
/// Not ported, for shipped play reaches none of them (as for [`model_animation_tree_get_clip_length`]): a node index with
/// no entry array (0x00813F01) or at or past its count (0x00813F1B), which read the array's default entry instead
/// (0x00C31A1C, at 0x00813F4F: no clip, so false), and a null entry address (0x00813F27).
pub fn model_animation_tree_is_additive(entry_clip: Option<Option<bool>>) -> Option<bool> {
    entry_clip.map(|additive| additive.unwrap_or(false))
}

/// `Animation::ModelAnimationTree::IsOverride` (0x00813F70): whether the clip a tree plays for a node overrides what
/// plays. `entry_clip` is the entry of the node `FindNode` (slot 0x70, 0x00813720) found, as its clip's
/// AnimationIsOverride (4012, the loaded `ModelAnimation`'s byte at +0x2C, read at 0x00813FCE), or `Some(None)` where the
/// entry holds no clip (its pointer 0, the JZ at 0x00813FBE: false, written at 0x00813FEC); none where the tree has no
/// such node (-1, the JZ at 0x00813F8A). `None` for no node: the exe then answers false and leaves its `out` byte as its
/// caller set it; for a found node it answers true with `out` the flag.
///
/// Not ported, for shipped play reaches none of them (as for [`model_animation_tree_get_clip_length`]): a node index with
/// no entry array (0x00813F91) or at or past its count (0x00813FAB), which read the array's default entry instead
/// (0x00C31A1C, at 0x00813FDF: no clip, so false), and a null entry address (0x00813FB7).
pub fn model_animation_tree_is_override(entry_clip: Option<Option<bool>>) -> Option<bool> {
    entry_clip.map(|is_override| is_override.unwrap_or(false))
}

/// A name without the `.anb` that may end it.
fn bare(name: &str) -> &str {
    match name.len().checked_sub(4) {
        Some(at) if name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(".anb") => &name[..at],
        _ => name,
    }
}

/// The name `AnimBase::AddTree` (0x00A61B10) keeps: without the four characters of an `.anb`, `.cub` or `.dlb` that ends it (each
/// tested with an ends-with that compares without case, 0x00A61B98 and on; the four erased, `FUN_004C3F90`; the 0x00A61B7F the register named lies inside the `MOV` before the first test).
/// The length of the extension `AddTree` cuts off (`ADD ECX, -0x4` at 0x00A61BB8, the erase of four characters).
const EXTENSION_LEN: usize = 4;

fn added_name(name: &str) -> &str {
    match name.len().checked_sub(EXTENSION_LEN) {
        Some(at)
            if name.is_char_boundary(at)
                && [".anb", ".cub", ".dlb"]
                    .iter()
                    .any(|e| name[at..].eq_ignore_ascii_case(e)) =>
        {
            &name[..at]
        }
        _ => name,
    }
}

/// The trees of an animation set, by name, the first searched first: the one list a creature's clips are found in (its
/// appearance's trees, its weapon set's and wielded items', its modes' and abilities'), in the order the animation set
/// (`AnimBase` +0x64) holds them and the exe's functions move them. Nothing else keeps that order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeSet {
    names: Vec<String>,
    /// The list's arrangement as a number (the names, without case, in order): what a cache of the clips the list finds is
    /// keyed by, so it can never be of an order the list is no longer in.
    stamp: u64,
}

impl TreeSet {
    /// The arrangement now: equal for equal lists, and changed by any change of the names or their order.
    pub fn stamp(&self) -> u64 {
        self.stamp
    }

    fn restamp(&mut self) {
        // FNV-1a over each name's lower-cased bytes and a separator.
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for name in &self.names {
            for byte in name.bytes().map(|b| b.to_ascii_lowercase()).chain([0]) {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        self.stamp = hash;
    }

    /// A tree added after the others, as the set is built, its name as given.
    pub fn add(&mut self, name: &str) {
        self.names.push(name.to_owned());
        self.restamp();
    }

    /// `ApplyAnimationTree`'s effect on the set (see [`APPLY`]), and the row it plays again, if any, for the caller to play with a
    /// blend of -2.0 at speed 1.0. A tree the set already has is not added twice: `AnimBase::AddTree` asks `StringList::Contains` (0x004C5B30), a
    /// `std::find` over the names with `std::operator==` (0x004C53C0), which compares with case, the name it was given without its
    /// extension ([`added_name`]).
    pub fn apply(&mut self, kind: i32, name: &str, playing: Option<Playing<'_>>) -> Replay {
        if name.is_empty() {
            return None;
        }
        match kind {
            APPLY | APPLY_FIRST => {
                let added = added_name(name);
                if !self.names.iter().any(|n| n == added) {
                    self.names.push(added.to_owned());
                    self.restamp();
                }
                if kind == APPLY_FIRST {
                    self.move_tree(name, 0);
                }
                None
            }
            REMOVE => {
                let root = playing
                    .as_ref()
                    .and_then(|p| self.names().find(|t| (p.has)(t, p.row)).map(str::to_owned));
                if let Some(at) = self.index_of(name) {
                    self.names.remove(at);
                    self.restamp();
                }
                let playing = playing?;
                // The root starts empty and takes `GetClipRootTreeName`'s answer where it has one (0x006B5BB9), and is compared
                // with the name, its `.anb` cut off, by `std::operator==` (0x004C0DE0 at 0x006B5C38): with case.
                (root.unwrap_or_default() == bare(name)).then_some(if playing.loops { playing.row } else { 1 })
            }
            _ => None,
        }
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.iter().map(String::as_str)
    }

    pub fn index_of(&self, name: &str) -> Option<usize> {
        let name = bare(name);
        if name.is_empty() {
            return None;
        }
        self.names.iter().position(|n| bare(n).eq_ignore_ascii_case(name))
    }

    /// `AnimBase::SwapTreesIfOutOfOrder` (0x00A5E090): where both trees are in the set and `second` is before `first`, the two
    /// change places (each takes the other's slot). Anything else does nothing.
    pub fn swap_trees_if_out_of_order(&mut self, first: &str, second: &str) {
        if let (Some(a), Some(b)) = (self.index_of(first), self.index_of(second))
            && b < a
        {
            self.names.swap(a, b);
            self.restamp();
        }
    }

    /// `AnimBase::MoveTreeBefore` (0x00A60980): where both trees are in the set and `tree` is behind `before`, `tree` is taken
    /// out and put in `before`'s place, which goes one behind. Anything else does nothing.
    pub fn move_tree_before(&mut self, tree: &str, before: &str) {
        if let (Some(from), Some(to)) = (self.index_of(tree), self.index_of(before))
            && to < from
        {
            let name = self.names.remove(from);
            self.names.insert(to, name);
            self.restamp();
        }
    }

    /// `AnimBase::MoveTreeToPosition` (0x00A60810): the tree to position `to` (0 first, [`LAST`] last, else that index). An
    /// empty name does nothing (its length at +0x14 tested, 0x00A60846). The name asked is cut of an `.anb` that ends it
    /// (an ends-with without case, `FUN_004C0F10` at 0x00A60882, the four erased by `FUN_004C3F90`), then found in the
    /// list by `Core::VectorIndexOf` (0x0051F550, a `std::find` with `operator==`, 0x004C53C0): with case, against the
    /// names as the list holds them (`AddTree` has cut their extensions). A tree already where it is asked to be stays
    /// (0x00A60923, 0x00A60907, 0x00A608E9); another is taken out (`RemoveAt`) and put back at the position (`InsertAt`
    /// 0x00A60936, `push_back` 0x00A6091A for the last mark).
    ///
    /// Not ported: the lock on the set's mutex (+0xF4, 0x00A608B9 to 0x00A60944), for the set is changed through
    /// `&mut self`; and a negative position, which the exe compares as any other index (0x00A608E9) and hands to
    /// `InsertAt`. Every caller passes 0 or the last mark but `LoadAppearanceTree` (0x006A16CC), which passes the index
    /// (`FindTreeIndex`) of the tree it has just replaced, -1 where the set did not hold it: that replacement Paragon does
    /// not make ([`TreeSet::for_appearance`] builds the set anew), so a negative position moves nothing here.
    pub fn move_tree(&mut self, name: &str, to: i32) {
        if name.is_empty() {
            return;
        }
        let wanted = bare(name);
        let Some(from) = self.names.iter().position(|n| n == wanted) else {
            return;
        };
        let before = self.names.clone();
        match to {
            0 => {
                if from != 0 {
                    let tree = self.names.remove(from);
                    self.names.insert(0, tree);
                }
            }
            LAST => {
                if from + 1 != self.names.len() {
                    let tree = self.names.remove(from);
                    self.names.push(tree);
                }
            }
            _ => {
                if usize::try_from(to).is_ok_and(|to| to != from) {
                    let tree = self.names.remove(from);
                    let to = usize::try_from(to).unwrap_or(0).min(self.names.len());
                    self.names.insert(to, tree);
                }
            }
        }
        if self.names != before {
            self.restamp();
        }
    }

    /// `AnimBase::FindNodeByAnimationId` (0x00A5E500): the node the first tree of the list, from index 0, holds for the
    /// animation row, `node` answering for one tree (the tree found by its name in the set's map at +0x38, 0x00A5E5C7, and
    /// its id map at +4 asked for the row, `Core::MapFindValue` 0x005D0AB0 at 0x00A5E620). A tree with no node for the row
    /// passes on to the next (0x00A5E62F); none where no tree has one, and none for row 0, which asks no tree (0x00A5E533).
    pub fn find_node_by_animation_id<T>(&self, row: i32, node: impl Fn(&str, i32) -> Option<T>) -> Option<T> {
        if row == 0 {
            return None;
        }
        self.names().find_map(|tree| node(tree, row))
    }

    /// The facade's query: `ask` of the tree named, or, with no name, of each tree in order until one answers.
    pub fn ask<T>(&self, tree: &str, ask: impl Fn(&str) -> Option<T>) -> Option<T> {
        if tree.is_empty() {
            self.names().find_map(ask)
        } else {
            self.index_of(tree).and_then(|i| ask(&self.names[i]))
        }
    }
}

/// bitm_base, table 6 (`CRules::GetString(6, base item, column, out)`).
const TABLE_ITEMS: i32 = 6;

/// The trees apr_base gives an appearance (`AppearanceEntry::Load` 0x00748370: +0xC ModelTree, +0x28 CombatModelTree, +0x44
/// OverlayTree, +0x7C AmbientOverride), as the entry names them: the names `SetCombatTrees` (0x006A7F30) and
/// `UpdateWeaponTrees` (0x006A56B0) move, with no `_fem` change (`LoadAppearanceTree` 0x006A1470 puts a female's in the set, the
/// moves look for the entry's). An empty name is a column the row leaves empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppearanceTrees {
    pub model: String,
    pub ambient: String,
    pub movement: String,
    pub combat_model: String,
    pub combat_move: String,
    pub overlay: String,
    pub override_tree: String,
}

impl AppearanceTrees {
    /// The row's trees (apr_base, table 2); none read where the host has no table.
    pub fn of(data: &dyn Data, appearance: i32) -> Self {
        let name = |column: &str| {
            data.m2da_string(TABLE_APPEARANCE, column, appearance, "")
                .unwrap_or_default()
        };
        Self {
            model: name("ModelTree"),
            ambient: name("AmbientOverride"),
            movement: name("MovementTree"),
            combat_model: name("CombatModelTree"),
            combat_move: name("CombatMoveTree"),
            overlay: name("OverlayTree"),
            override_tree: name("OverrideTree"),
        }
    }

    /// `ScriptBackend::ForScript_IsHumanoid` (0x006A25A0), the gate of `RefreshWeaponStyleTrees` (0x006B8D40) and
    /// `ApplyWieldModelTrees` (0x006B78D0): the appearance is a combat humanoid. Read here as the data says it, the
    /// CombatModelTree naming `combat_humanoid` (`CAppearance::IsCombatHumanoid` 0x0069F030: the name
    /// searched with its case, as `combat_humanoid_look` does).
    pub fn is_combat_humanoid(&self) -> bool {
        // `wstring::find` at 0x0069F0B7 is case-sensitive: "Combat_Humanoid" is no combat humanoid.
        self.combat_model.contains("combat_humanoid")
    }
}

impl TreeSet {
    /// The trees of a model as `CCCreature::BuildModel` (0x006BDC70) loads them: `AnimBase::LoadAppearanceTree` (0x006A1470) for
    /// ModelTree (0x500976EC), AmbientOverride (0x367842F0), MovementTree (0xEB48D02A), CombatModelTree (0xDE80B418),
    /// CombatMoveTree (0x75F492EC), OverlayTree (0x4375DAC6) and OverrideTree (0xD56E6E09), in that order, each added after the
    /// last (`AddTree` 0x00A61B10, a tree already in the set not twice). A female's (gender 2) tree is the `<stem>_fem.anb` where
    /// the install has it (`has_resource`), in the column's place. An empty column adds nothing; the first load of a creature
    /// has no earlier trees for the call to take out.
    pub fn for_appearance(a: &AppearanceTrees, female: bool, has_resource: &dyn Fn(&str) -> bool) -> Self {
        let mut set = Self::default();
        for column in [
            &a.model,
            &a.ambient,
            &a.movement,
            &a.combat_model,
            &a.combat_move,
            &a.overlay,
            &a.override_tree,
        ] {
            if column.is_empty() {
                continue;
            }
            let fem = female
                .then(|| column.rsplit_once('.').map(|(stem, _)| format!("{stem}_fem.anb")))
                .flatten()
                .filter(|name| has_resource(name));
            set.apply(APPLY, fem.as_deref().unwrap_or(column), None);
        }
        set
    }

    /// The trees' part of `CCCreature::SetCombatTrees` (0x006A7F30), for a creature whose appearance has a ModelTree and a
    /// CombatModelTree (0x006A8113's two tests; without them nothing moves). On: the CombatModelTree and the ModelTree change
    /// places where the ModelTree is first (`SwapTreesIfOutOfOrder(+0x28, +0xC)` 0x006A8171), the AmbientOverride goes last
    /// (`MoveTreeToPosition(+0x7C, 0x7FFFFFFF)` 0x006A81BC, when it has one), and each of the creature's active modes' BlendTree
    /// (`modes`, in the stats' list's order) goes first (0x006A823C), so the last mode is first. Off: the two change places
    /// where the CombatModelTree is first (`SwapTreesIfOutOfOrder(+0xC, +0x28)`), then the ModelTree goes first and the
    /// AmbientOverride in front of it (0x006A818B, 0x006A8194). A tree the set lacks moves nowhere.
    pub fn set_combat_trees(&mut self, on: bool, a: &AppearanceTrees, modes: &[String]) {
        if a.model.is_empty() || a.combat_model.is_empty() {
            return;
        }
        if on {
            self.swap_trees_if_out_of_order(&a.combat_model, &a.model);
            if !a.ambient.is_empty() {
                self.move_tree(&a.ambient, LAST);
            }
            for tree in modes.iter().filter(|t| !t.is_empty()) {
                self.move_tree(tree, 0);
            }
        } else {
            self.swap_trees_if_out_of_order(&a.model, &a.combat_model);
            self.move_tree(&a.model, 0);
            if !a.ambient.is_empty() {
                self.move_tree(&a.ambient, 0);
            }
        }
    }

    /// The trees' part of `CCCreature::UpdateWeaponTrees` (0x006A56B0), made at a draw (`equip`: the events EquipR and EquipL)
    /// or a sheathe (UnequipR and UnequipL, and the refresh `RefreshWieldedWeapons` makes after an item changes): the wield
    /// trees are moved in front of the appearance's CombatModelTree and OverlayTree, and at a sheathe those in front of the
    /// wield trees (`AnimBase::MoveTreeBefore` 0x00A60980, the tree first and the one it goes before second: 0x006A592B,
    /// 0x006A5969 and 0x006A5959). The moves are made whichever hand the event is of.
    pub fn update_weapon_trees(&mut self, equip: bool, a: &AppearanceTrees, wield: &WieldTrees) {
        if equip {
            self.move_tree_before(&wield.tree, &a.combat_model);
            self.move_tree_before(&wield.overlay, &a.overlay);
        } else {
            self.move_tree_before(&a.combat_model, &wield.tree);
            self.move_tree_before(&a.overlay, &wield.overlay);
        }
    }
}

/// A weapon set's trees (`WeaponSetRecord`: +4 its tree, +0x20 its overlay tree), the records the exe makes at start-up:
/// 0 `OW.anb` and `OWOverlay.anb` (0x00AD2FC0), 1 WS (0x00AD3060), 2 TW (0x00AD3100), 3 DW (0x00AD31A0), and -1, the none record
/// (`CCCombatData::s_weaponSetNone`, 0x00AD2F20) with two empty names.
pub fn weapon_set_trees(record: i32) -> (&'static str, &'static str) {
    match record {
        0 => ("OW.anb", "OWOverlay.anb"),
        1 => ("WS.anb", "WSOverlay.anb"),
        2 => ("TW.anb", "TWOverlay.anb"),
        3 => ("DW.anb", "DWOverlay.anb"),
        _ => ("", ""),
    }
}

/// `CCCombatData::ChooseWeaponSetRecord` (0x007C3500) over the two hands, each as its bitm_base `Type` and whether it is
/// two-handed: a main hand of Type 2 (a melee weapon) that is two-handed gives TW (2), else with the off hand empty OW (0),
/// a Type 3 off hand (a shield) WS (1), a Type 2 off hand DW (3); anything else the none record (-1).
pub fn choose_weapon_set_record(main: Option<(i32, bool)>, off: Option<(i32, bool)>) -> i32 {
    match (main, off) {
        (Some((2, true)), _) => 2,
        (Some((2, false)), None) => 0,
        (Some((2, false)), Some((3, _))) => 1,
        (Some((2, false)), Some((2, _))) => 3,
        _ => -1,
    }
}

/// An item's wield trees as bitm_base gives them (`CRules::GetString(6, base item, 0x8BF8FC78 WieldModel / 0x543CC507
/// WieldModelOverlay)`, `GetInt(.., 0xD5B0AE22 EquippableSlots)`): empty where the cell is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WieldModel {
    pub tree: String,
    pub overlay: String,
    pub equippable_slots: i32,
}

impl WieldModel {
    pub fn of(data: &dyn Data, base_item: i32) -> Self {
        let text = |column: &str| data.m2da_string(TABLE_ITEMS, column, base_item, "").unwrap_or_default();
        Self {
            tree: text("WieldModel"),
            overlay: text("WieldModelOverlay"),
            equippable_slots: data
                .m2da_int(TABLE_ITEMS, "EquippableSlots", base_item, "")
                .unwrap_or(0),
        }
    }
}

/// The wield trees `UpdateWeaponTrees` (0x006A56B0) moves: the weapon set record's (+4 and +0x20), and where one is empty the
/// main hand item's (0x006A5765, 0x006A5832: the item's WieldModel and WieldModelOverlay, taken where they are not empty;
/// 0x006A57C7, 0x006A5894). No item in the main hand leaves the name empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WieldTrees {
    pub tree: String,
    pub overlay: String,
}

impl WieldTrees {
    pub fn of(record: i32, main_hand: Option<&WieldModel>) -> Self {
        let (tree, overlay) = weapon_set_trees(record);
        let pick = |named: &str, item: Option<&str>| {
            if named.is_empty() {
                item.filter(|i| !i.is_empty()).unwrap_or("").to_owned()
            } else {
                named.to_owned()
            }
        };
        Self {
            tree: pick(tree, main_hand.map(|m| m.tree.as_str())),
            overlay: pick(overlay, main_hand.map(|m| m.overlay.as_str())),
        }
    }
}

/// The blend `ApplyWieldModelTrees` (0x006B78D0) asks the body overlay's slot 0 with (`s_wieldBodyOverlayWeight`, 0x00B0F26C).
pub const WIELD_BODY_OVERLAY_BLEND: f32 = 0.05;

/// What `CCCreature::ApplyWieldModelTrees` (0x006B78D0) does for an item: the trees it applies, each as
/// `ApplyAnimationTree(kind, tree, 0)` (0x006B5B30) in order, and whether it asks the body overlay's slot 0 at
/// [`WIELD_BODY_OVERLAY_BLEND`] (`SetBodyOverlayWeightSlot0` 0x006A6D90).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WieldApplied {
    pub trees: Vec<String>,
    pub ask_body_overlay: bool,
}

/// `CCCreature::ApplyWieldModelTrees` (0x006B78D0) for an item equipped (kind 0) or taken off (kind 2; the caller applies
/// `kind`): nothing for a creature that is not a humanoid (0x006B790E); otherwise the WieldModel tree where it has a name
/// (0x006B7950), then, where the item's EquippableSlots has bit 0x10 (0x006B79C0) the body overlay is asked and the
/// WieldModelOverlay tree is not applied, else that tree where it has a name (0x006B79DA).
pub fn apply_wield_model_trees(humanoid: bool, item: &WieldModel) -> WieldApplied {
    let mut applied = WieldApplied::default();
    if !humanoid {
        return applied;
    }
    if !item.tree.is_empty() {
        applied.trees.push(item.tree.clone());
    }
    if item.equippable_slots & 0x10 != 0 {
        applied.ask_body_overlay = true;
    } else if !item.overlay.is_empty() {
        applied.trees.push(item.overlay.clone());
    }
    applied
}

/// `CCCreature::RefreshWeaponStyleTrees` (0x006B8D40): for a humanoid whose chosen record differs from the stored one
/// (`CCCombatData` +0x1C), the old record's tree and overlay tree are removed (kind 2) and the new ones applied (kind 0), in
/// that order (the four `ApplyAnimationTree` calls); each as `(kind, tree)`. An empty name applies to nothing (0x006B5B3E), so
/// the none record's are left out here.
pub fn refresh_weapon_style_trees(humanoid: bool, stored: i32, chosen: i32) -> Vec<(i32, &'static str)> {
    if !humanoid || stored == chosen {
        return Vec::new();
    }
    let (old, new) = (weapon_set_trees(stored), weapon_set_trees(chosen));
    [(REMOVE, old.0), (REMOVE, old.1), (APPLY, new.0), (APPLY, new.1)]
        .into_iter()
        .filter(|(_, tree)| !tree.is_empty())
        .collect()
}

/// `CCCreature::AddWeaponAnimationTrees(kind)` (0x006B8E70): the main hand item's WieldModel and WieldModelOverlay (where it has
/// names), then the weapon set record's tree and overlay tree, each as `ApplyAnimationTree(kind, tree, 0)`.
pub fn add_weapon_animation_trees(record: i32, main_hand: Option<&WieldModel>) -> Vec<String> {
    let (tree, overlay) = weapon_set_trees(record);
    main_hand
        .into_iter()
        .flat_map(|m| [m.tree.as_str(), m.overlay.as_str()])
        .chain([tree, overlay])
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The trees of a creature whose model was just built (`CCCreature::BuildModel` 0x006BDC70): the appearance's
/// ([`TreeSet::for_appearance`]), `SetCombatTrees` with its combat state (`IsInCombat`) and its modes, then for a humanoid
/// `RefreshWeaponStyleTrees` (the record unchanged from the stored one: nothing), `AddWeaponAnimationTrees(0)` and
/// `UpdateWeaponTrees(0, 0)`: the weapons sheathed, the appearance's trees in front of the wield trees.
pub fn built_trees(
    a: &AppearanceTrees,
    female: bool,
    has_resource: &dyn Fn(&str) -> bool,
    in_combat: bool,
    modes: &[String],
    record: i32,
    main_hand: Option<&WieldModel>,
) -> TreeSet {
    let mut set = TreeSet::for_appearance(a, female, has_resource);
    set.set_combat_trees(in_combat, a, modes);
    if a.is_combat_humanoid() {
        for tree in add_weapon_animation_trees(record, main_hand) {
            set.apply(APPLY, &tree, None);
        }
        set.update_weapon_trees(false, a, &WieldTrees::of(record, main_hand));
    }
    set
}

/// The creature's main hand item (slot 0 of its active set) as bitm_base names its wield trees; none for an empty hand.
fn main_hand_wield(world: &crate::world::World, data: &dyn Data, creature: u32) -> Option<WieldModel> {
    let item = *world.get(creature)?.equipped.get(&0)?;
    let base = world.get(item)?.item.as_ref()?.base_item;
    Some(WieldModel::of(data, base))
}

/// The wield trees `UpdateWeaponTrees` (0x006A56B0) moves for a creature now: its weapon set record's (`CCCombatData` +0x1C), and
/// its main hand item's where the record has none ([`WieldTrees::of`]).
pub fn wield_trees_of(world: &crate::world::World, data: &dyn Data, creature: u32) -> WieldTrees {
    let record = world
        .get(creature)
        .and_then(|o| o.state.get(crate::world::creature::WEAPON_RECORD).copied())
        .unwrap_or(-1);
    WieldTrees::of(record, main_hand_wield(world, data, creature).as_ref())
}

/// The trees `BuildModel` (0x006BDC70) gives a creature's animation set ([`built_trees`]) from what the world holds: its
/// appearance, gender, combat state, modes, weapon set record and main hand item.
pub fn built_trees_of(
    world: &crate::world::World,
    data: &dyn Data,
    creature: u32,
    has_resource: &dyn Fn(&str) -> bool,
) -> Option<TreeSet> {
    let o = world.get(creature)?;
    let a = AppearanceTrees::of(data, o.appearance);
    let record = o
        .state
        .get(crate::world::creature::WEAPON_RECORD)
        .copied()
        .unwrap_or(-1);
    Some(built_trees(
        &a,
        o.state.get("gender").copied() == Some(2),
        has_resource,
        o.state.get("combat_state").copied().unwrap_or(0) == 1,
        &mode_trees(world, data, creature),
        record,
        main_hand_wield(world, data, creature).as_ref(),
    ))
}

/// The BlendTree of each of the creature's active modal abilities (`CCCreatureStats` +0xF8, the list `SetCombatTrees` walks at
/// 0x006A823C: abi_base's `BlendTree`), in the list's order; an empty name is kept out.
pub fn mode_trees(world: &crate::world::World, data: &dyn Data, creature: u32) -> Vec<String> {
    world
        .get(creature)
        .map(|o| {
            o.creature
                .modal
                .iter()
                .filter_map(|&ability| data.m2da_string(crate::TABLE_ABILITIES, "BlendTree", ability, ""))
                .filter(|t| !t.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x00813CD2-0x00813CDE: a node whose plays-once bit is clear loops.
    #[test]
    fn is_looping_0x00813ca0_a_node_without_the_plays_once_bit_loops() {
        assert_eq!(is_looping(Some(0)), Some(true));
    }

    /// 0x00813CDA: a node with the plays-once bit set plays once.
    #[test]
    fn is_looping_0x00813ca0_a_node_with_the_plays_once_bit_does_not_loop() {
        assert_eq!(is_looping(Some(NODE_PLAYS_ONCE)), Some(false));
    }

    /// 0x00813CDC masks with BL = 1: only bit 0 is read, the other bits change nothing.
    #[test]
    fn is_looping_0x00813ca0_reads_bit_0_alone() {
        assert_eq!(is_looping(Some(0xFE)), Some(true));
        assert_eq!(is_looping(Some(0x2)), Some(true));
        assert_eq!(is_looping(Some(0xFF)), Some(false));
        assert_eq!(is_looping(Some(0x100 | NODE_PLAYS_ONCE)), Some(false));
    }

    /// 0x00813CBA: FindNode's -1 (no node) returns false with `looping` unwritten: no answer.
    #[test]
    fn is_looping_0x00813ca0_answers_nothing_for_no_node() {
        assert_eq!(is_looping(None), None);
    }

    fn set(names: &[&str]) -> TreeSet {
        let mut set = TreeSet::default();
        for n in names {
            set.add(n);
        }
        set
    }

    fn order(set: &TreeSet) -> Vec<&str> {
        set.names().collect()
    }

    /// 0x00A60846: an empty name skips the whole function.
    #[test]
    fn move_tree_to_position_0x00a60810_an_empty_name_moves_nothing() {
        let mut s = set(&["a", "b", ""]);
        let stamp = s.stamp();
        s.move_tree("", 0);
        assert_eq!(order(&s), ["a", "b", ""]);
        assert_eq!(s.stamp(), stamp);
    }

    /// 0x00A60882 and 0x00A608A7: a trailing `.anb` is cut off, its case not minded, before the tree is looked up.
    #[test]
    fn move_tree_to_position_0x00a60810_cuts_an_anb_of_any_case() {
        let mut s = set(&["a", "b", "C"]);
        s.move_tree("C.ANB", 0);
        assert_eq!(order(&s), ["C", "a", "b"]);
        s.move_tree("b.Anb", 0);
        assert_eq!(order(&s), ["b", "C", "a"]);
        // Only an `.anb` is cut: another ending, and a name shorter than the four, are looked up as given.
        let mut s = set(&["a", "t.cub", "t", "anb"]);
        s.move_tree("t.cub", 0);
        assert_eq!(order(&s), ["t.cub", "a", "t", "anb"]);
        s.move_tree("anb", 0);
        assert_eq!(order(&s), ["anb", "t.cub", "a", "t"]);
    }

    /// 0x0051F550 (`std::find` with `operator==`, 0x004C53C0): the list is searched with case.
    #[test]
    fn move_tree_to_position_0x00a60810_finds_the_tree_with_case() {
        let mut s = set(&["a", "b", "C"]);
        s.move_tree("c", 0);
        s.move_tree("c.anb", 0);
        s.move_tree("A", LAST);
        assert_eq!(order(&s), ["a", "b", "C"]);
    }

    /// 0x0051F550 compares the asked name, `.anb` cut, with the names as the list holds them: a name held with its
    /// `.anb` (none `AddTree` keeps) is not found by its stem.
    #[test]
    fn move_tree_to_position_0x00a60810_does_not_cut_the_held_names() {
        let mut s = set(&["a", "b.anb"]);
        s.move_tree("b", 0);
        s.move_tree("b.anb", 0);
        assert_eq!(order(&s), ["a", "b.anb"]);
    }

    /// 0x00A608D4: a name the list lacks moves nothing and the arrangement is the same.
    #[test]
    fn move_tree_to_position_0x00a60810_a_missing_tree_moves_nothing() {
        let mut s = set(&["a", "b"]);
        let stamp = s.stamp();
        s.move_tree("zz", 0);
        s.move_tree("zz", LAST);
        s.move_tree("zz", 1);
        assert_eq!(order(&s), ["a", "b"]);
        assert_eq!(s.stamp(), stamp);
    }

    /// 0x00A60921 to 0x00A60936: position 0 puts the tree first, the others in their order; one already first stays.
    #[test]
    fn move_tree_to_position_0x00a60810_zero_puts_it_first() {
        let mut s = set(&["a", "b", "c", "d"]);
        s.move_tree("c", 0);
        assert_eq!(order(&s), ["c", "a", "b", "d"]);
        let stamp = s.stamp();
        s.move_tree("c", 0);
        assert_eq!(order(&s), ["c", "a", "b", "d"]);
        assert_eq!(s.stamp(), stamp);
    }

    /// 0x00A608FD to 0x00A6091A: the 0x7FFFFFFF mark puts the tree last, the others in their order; one already last stays.
    #[test]
    fn move_tree_to_position_0x00a60810_the_last_mark_puts_it_last() {
        let mut s = set(&["a", "b", "c", "d"]);
        s.move_tree("b", LAST);
        assert_eq!(order(&s), ["a", "c", "d", "b"]);
        let stamp = s.stamp();
        s.move_tree("b", LAST);
        assert_eq!(order(&s), ["a", "c", "d", "b"]);
        assert_eq!(s.stamp(), stamp);
    }

    /// 0x00A608E9 to 0x00A60936: any other position takes the tree out and inserts it at that index; one already there stays.
    #[test]
    fn move_tree_to_position_0x00a60810_another_position_is_the_index() {
        let mut s = set(&["a", "b", "c", "d"]);
        s.move_tree("a", 2);
        assert_eq!(order(&s), ["b", "c", "a", "d"]);
        s.move_tree("d", 1);
        assert_eq!(order(&s), ["b", "d", "c", "a"]);
        let stamp = s.stamp();
        s.move_tree("d", 1);
        assert_eq!(order(&s), ["b", "d", "c", "a"]);
        assert_eq!(s.stamp(), stamp);
    }

    /// A move changes only the order: the same names, each once, before and after.
    #[test]
    fn move_tree_to_position_0x00a60810_keeps_the_names() {
        let mut s = set(&["a", "b", "c"]);
        for (name, to) in [("c", 0), ("a", LAST), ("b", 1), ("c.ANB", 2)] {
            s.move_tree(name, to);
            let mut held = order(&s);
            held.sort_unstable();
            assert_eq!(held, ["a", "b", "c"]);
        }
    }

    /// `ApplyAnimationTree` kind 1 (0x006B5CB4): `AddTree` cuts the extension of any case and the move finds the cut name.
    #[test]
    fn apply_first_moves_the_added_tree_first_through_move_tree_to_position_0x00a60810() {
        let mut s = TreeSet::default();
        s.apply(APPLY, "a.anb", None);
        s.apply(APPLY, "b.anb", None);
        s.apply(APPLY_FIRST, "b.ANB", None);
        assert_eq!(order(&s), ["b", "a"]);
    }

    fn has_in(trees: &'static [(&'static str, i32)]) -> impl Fn(&str, i32) -> bool {
        move |t, row| trees.contains(&(t, row))
    }

    #[test]
    fn applying_adds_once_at_the_end_and_kind_one_puts_it_first() {
        let mut s = set(&["own"]);
        assert_eq!(s.apply(APPLY, "Stance.anb", None), None);
        assert_eq!(s.apply(APPLY, "Stance.cub", None), None);
        assert_eq!(order(&s), ["own", "Stance"], "the extension cut off, not added twice");
        s.apply(APPLY_FIRST, "other.anb", None);
        assert_eq!(order(&s), ["other", "own", "Stance"]);
        // An empty name, or an unknown kind, changes nothing.
        s.apply(APPLY, "", None);
        s.apply(7, "x", None);
        assert_eq!(s.names().count(), 3);
    }

    #[test]
    fn removing_the_tree_the_playing_clip_is_from_plays_it_again() {
        let has = has_in(&[("stance", 5), ("stance", 1)]);
        let playing = |loops| Playing {
            row: 5,
            loops,
            has: &has,
        };
        // A looping clip is played again as the same animation, from whatever tree has it now.
        let mut s = set(&["stance"]);
        assert_eq!(s.apply(REMOVE, "stance.anb", Some(playing(true))), Some(5));
        assert_eq!(s.names().count(), 0);
        // A one-shot goes to the pause.
        let mut s = set(&["stance"]);
        assert_eq!(s.apply(REMOVE, "stance", Some(playing(false))), Some(1));
        // The playing clip is from another tree first: no replay, the tree still goes.
        let mut s = set(&["other", "stance"]);
        let has = has_in(&[("other", 5), ("stance", 5)]);
        let playing = Playing {
            row: 5,
            loops: true,
            has: &has,
        };
        assert_eq!(s.apply(REMOVE, "stance", Some(playing)), None);
        assert_eq!(order(&s), ["other"]);
        // Nothing playing, or a tree the set lacks: nothing.
        let mut s = set(&["a"]);
        assert_eq!(s.apply(REMOVE, "zz", None), None);
        assert_eq!(order(&s), ["a"]);
    }

    /// `ApplyAnimationTree` (0x006B5B30) at 0x006B5B6F: an empty name does nothing for any kind, a removal's replay included.
    #[test]
    fn apply_animation_tree_0x006b5b30_empty_name_does_nothing() {
        let has = has_in(&[("", 5), ("a", 5)]);
        for kind in [APPLY, APPLY_FIRST, REMOVE] {
            let mut s = set(&["a", "b"]);
            let playing = Playing {
                row: 5,
                loops: true,
                has: &has,
            };
            assert_eq!(s.apply(kind, "", Some(playing)), None);
            assert_eq!(order(&s), ["a", "b"]);
        }
        assert!(
            !apply_animation_tree_restarts_look_at(""),
            "the look-at's restart is skipped too"
        );
    }

    /// 0x006B5CA4 (`AddTree`): kind 0 puts the tree last, its .anb, .cub or .dlb cut off, once.
    #[test]
    fn apply_animation_tree_0x006b5b30_kind_0_adds_last_once() {
        let mut s = set(&["own"]);
        s.apply(APPLY, "x.anb", None);
        s.apply(APPLY, "y.CUB", None);
        s.apply(APPLY, "z.dlb", None);
        s.apply(APPLY, "x.anb", None);
        s.apply(APPLY, "x", None);
        assert_eq!(order(&s), ["own", "x", "y", "z"]);
    }

    /// 0x006B5CB4: kind 1 moves the tree first after the add, one the set already holds as well.
    #[test]
    fn apply_animation_tree_0x006b5b30_kind_1_puts_it_first() {
        let mut s = set(&["a", "b", "c"]);
        s.apply(APPLY_FIRST, "c.anb", None);
        assert_eq!(order(&s), ["c", "a", "b"]);
        s.apply(APPLY_FIRST, "n.anb", None);
        assert_eq!(order(&s), ["n", "c", "a", "b"]);
    }

    /// 0x006B5BD6 (`RemoveTree`): kind 2 takes the tree out of the set.
    #[test]
    fn apply_animation_tree_0x006b5b30_kind_2_removes() {
        let mut s = set(&["a", "b", "c"]);
        assert_eq!(s.apply(REMOVE, "b.anb", None), None);
        assert_eq!(order(&s), ["a", "c"]);
        s.apply(REMOVE, "c", None);
        assert_eq!(order(&s), ["a"], "named without its .anb");
        s.apply(REMOVE, "zz", None);
        assert_eq!(order(&s), ["a"], "a tree the list lacks");
    }

    /// 0x006B5BB2: the root is read before the removal, the first tree that has the clip; only that tree's removal replays.
    #[test]
    fn apply_animation_tree_0x006b5b30_replays_only_for_the_root_tree() {
        let has = has_in(&[("a", 5), ("b", 5)]);
        let playing = || Playing {
            row: 5,
            loops: true,
            has: &has,
        };
        let mut s = set(&["a", "b"]);
        assert_eq!(
            s.apply(REMOVE, "a", Some(playing())),
            Some(5),
            "a is the root before it goes"
        );
        let mut s = set(&["a", "b"]);
        assert_eq!(s.apply(REMOVE, "b", Some(playing())), None, "a comes first");
    }

    /// 0x006B5C44, 0x006B5C6E: a looping clip is played again as its row, a one-shot goes to the pause (row 1).
    #[test]
    fn apply_animation_tree_0x006b5b30_replay_row() {
        let has = has_in(&[("a", 9)]);
        for (loops, row) in [(true, 9), (false, 1)] {
            let mut s = set(&["a"]);
            let playing = Playing {
                row: 9,
                loops,
                has: &has,
            };
            assert_eq!(s.apply(REMOVE, "a.anb", Some(playing)), Some(row));
        }
    }

    /// 0x006B5C05 cuts the .anb off without case; 0x006B5C38 (`std::operator==` 0x004C0DE0) compares with the root with case.
    #[test]
    fn apply_animation_tree_0x006b5b30_replay_compares_with_case() {
        let has = has_in(&[("stance", 5)]);
        let playing = || Playing {
            row: 5,
            loops: true,
            has: &has,
        };
        let mut s = set(&["stance"]);
        assert_eq!(s.apply(REMOVE, "stance.ANB", Some(playing())), Some(5));
        let mut s = set(&["stance"]);
        assert_eq!(s.apply(REMOVE, "Stance.anb", Some(playing())), None);
        let mut s = set(&["stance"]);
        assert_eq!(s.apply(REMOVE, "STANCE", Some(playing())), None);
    }

    /// 0x006B5BB9, 0x006B5C38: the replay compares names only, whether or not the set held the tree. With no tree holding the
    /// clip the root stays empty, which a name of only ".anb" matches.
    #[test]
    fn apply_animation_tree_0x006b5b30_replay_is_by_name_not_by_removal() {
        let has = has_in(&[]);
        let playing = || Playing {
            row: 4,
            loops: false,
            has: &has,
        };
        let mut s = set(&["a"]);
        assert_eq!(s.apply(REMOVE, ".anb", Some(playing())), Some(1));
        assert_eq!(order(&s), ["a"], "the set held no such tree");
        let mut s = set(&["a"]);
        assert_eq!(s.apply(REMOVE, "zz", Some(playing())), None);
    }

    /// 0x006B5B8D: a kind other than 0, 1 and 2 changes no tree and plays nothing again.
    #[test]
    fn apply_animation_tree_0x006b5b30_other_kinds_do_nothing() {
        let has = has_in(&[("a", 5)]);
        for kind in [3, 4, 100, -1] {
            let mut s = set(&["a", "b"]);
            let playing = Playing {
                row: 5,
                loops: true,
                has: &has,
            };
            assert_eq!(s.apply(kind, "a", Some(playing)), None);
            assert_eq!(s.apply(kind, "c", None), None);
            assert_eq!(order(&s), ["a", "b"]);
        }
    }

    /// 0x006B5CCF to 0x006B5CD8: every kind joins at `GetLookAt` and `LookAt::StartPartClips` (0x006C9EF0), a kind that is none
    /// of the three too (0x006B5B8D jumps there), so the restart hangs on the name alone; an empty one skips it (0x006B5B6F).
    #[test]
    fn apply_animation_tree_0x006b5b30_restarts_the_look_at_for_a_name() {
        assert!(apply_animation_tree_restarts_look_at("stance"));
        assert!(apply_animation_tree_restarts_look_at("stance.anb"));
        assert!(apply_animation_tree_restarts_look_at(".anb"));
        assert!(!apply_animation_tree_restarts_look_at(""));
    }

    #[test]
    fn the_last_mark_is_the_lowest_priority_and_the_first_hit_wins() {
        // The combat set is marked 0x7FFFFFFF: a node both sets have resolves to the explore one.
        let mut s = set(&["combat", "explore"]);
        s.move_tree("combat", LAST);
        let has = |tree: &str| (tree == "combat" || tree == "explore").then(|| tree.to_owned());
        assert_eq!(s.ask("", has).as_deref(), Some("explore"));
    }

    /// The trees that hold a node for a row, as `AnimBase::GetNodeById` (0x00A5E390) finds them.
    const NODES: &[(&str, i32)] = &[("own", 5), ("combat", 5), ("combat", 7)];

    /// `CCCreature::HasAnimation` (0x00694E70) asked through the set: the row's own node in any tree, from index 0.
    fn has_animation(s: &TreeSet, row: i32) -> bool {
        s.ask("", |tree| NODES.contains(&(tree, row)).then_some(())).is_some()
    }

    /// 0x00694E7A: a creature with no animation base (+0x154 is 0) has no trees, so it has no row and no tree is asked.
    #[test]
    fn has_animation_0x00694e70_no_base_has_no_row() {
        let s = TreeSet::default();
        let asked = std::cell::Cell::new(false);
        let found = s.ask("", |_| {
            asked.set(true);
            Some(())
        });
        assert_eq!(found, None);
        assert!(!asked.get());
        assert!(!has_animation(&s, 5));
    }

    /// 0x00694E81 and 0x00694E88: with a base, a row is had exactly when some tree holds its node, whichever tree that is.
    #[test]
    fn has_animation_0x00694e70_a_node_in_any_tree() {
        let s = set(&["own", "combat"]);
        assert!(has_animation(&s, 5));
        assert!(has_animation(&s, 7), "only the second tree has it");
        assert!(!has_animation(&s, 8), "no tree has it");
        let first = s.ask("", |tree| NODES.contains(&(tree, 5)).then(|| tree.to_owned()));
        assert_eq!(first.as_deref(), Some("own"), "the search runs from index 0");
    }

    /// 0x00694E81: the row is passed on unchanged; a row the trees lack is not had, even where its Replacement is (following it
    /// is `CCObject::Play`'s, 0x0069B3D0).
    #[test]
    fn has_animation_0x00694e70_asks_only_the_row_itself() {
        let s = set(&["own"]);
        // Row 6 lacks a node; say its Replacement is row 5, which "own" has.
        assert!(!has_animation(&s, 6));
        assert!(has_animation(&s, 5));
    }

    /// A tree's id map as `MapFindValue` (0x005D0AB0) answers it: the node `(tree, row)` where `nodes` holds the pair.
    /// Records each tree asked and the row it was asked for.
    fn find_node(
        s: &TreeSet,
        row: i32,
        nodes: &[(&str, i32)],
        asked: &std::cell::RefCell<Vec<(String, i32)>>,
    ) -> Option<String> {
        s.find_node_by_animation_id(row, |tree, row| {
            asked.borrow_mut().push((tree.to_owned(), row));
            nodes.contains(&(tree, row)).then(|| format!("{tree}:{row}"))
        })
    }

    /// 0x00A5E52B, 0x00A5E533: row 0 answers none before the lock, and no tree is asked, even one holding a node of id 0.
    #[test]
    fn find_node_by_animation_id_0x00a5e500_row_0_asks_no_tree() {
        let s = set(&["a", "b"]);
        let asked = std::cell::RefCell::new(Vec::new());
        assert_eq!(find_node(&s, 0, &[("a", 0), ("b", 0)], &asked), None);
        assert!(asked.borrow().is_empty());
    }

    /// 0x00A5E62D: the first tree of the list holding the node answers, and no later tree is asked.
    #[test]
    fn find_node_by_animation_id_0x00a5e500_first_tree_in_order_wins() {
        let s = set(&["a", "b", "c"]);
        let asked = std::cell::RefCell::new(Vec::new());
        let found = find_node(&s, 5, &[("b", 5), ("c", 5)], &asked);
        assert_eq!(found.as_deref(), Some("b:5"));
        let trees: Vec<_> = asked.borrow().iter().map(|(t, _)| t.clone()).collect();
        assert_eq!(trees, ["a", "b"]);
    }

    /// 0x00A5E629, 0x00A5E62F: a tree without the node passes the search on to the next one, which answers.
    #[test]
    fn find_node_by_animation_id_0x00a5e500_a_tree_without_the_node_passes_on() {
        let s = set(&["a", "b", "c"]);
        let asked = std::cell::RefCell::new(Vec::new());
        let found = find_node(&s, 7, &[("a", 5), ("c", 7)], &asked);
        assert_eq!(found.as_deref(), Some("c:7"));
        assert_eq!(asked.borrow().len(), 3);
    }

    /// 0x00A5E563, 0x00A5E585, 0x00A5E653: no tree with the node, or no trees at all, answers none, every tree asked.
    #[test]
    fn find_node_by_animation_id_0x00a5e500_no_tree_has_it_is_none() {
        let asked = std::cell::RefCell::new(Vec::new());
        assert_eq!(find_node(&set(&["a", "b"]), 9, &[("a", 5)], &asked), None);
        let trees: Vec<_> = asked.borrow().iter().map(|(t, _)| t.clone()).collect();
        assert_eq!(trees, ["a", "b"]);
        asked.borrow_mut().clear();
        assert_eq!(find_node(&TreeSet::default(), 9, &[("a", 9)], &asked), None);
        assert!(asked.borrow().is_empty());
    }

    /// 0x00A5E613-0x00A5E61C: the row is each tree's key unchanged.
    #[test]
    fn find_node_by_animation_id_0x00a5e500_asks_each_tree_for_the_row_itself() {
        let s = set(&["a", "b"]);
        let asked = std::cell::RefCell::new(Vec::new());
        assert_eq!(find_node(&s, 0x150, &[], &asked), None);
        assert_eq!(*asked.borrow(), [("a".to_owned(), 0x150), ("b".to_owned(), 0x150)]);
    }

    /// The list's order (`MoveTree` 0x00A60810) is the search's: a tree moved first answers over the one before it.
    #[test]
    fn find_node_by_animation_id_0x00a5e500_follows_the_lists_moves() {
        let mut s = set(&["own", "combat"]);
        let nodes = [("own", 5), ("combat", 5)];
        let asked = std::cell::RefCell::new(Vec::new());
        assert_eq!(find_node(&s, 5, &nodes, &asked).as_deref(), Some("own:5"));
        s.move_tree("combat", 0);
        assert_eq!(find_node(&s, 5, &nodes, &asked).as_deref(), Some("combat:5"));
        s.move_tree("combat", LAST);
        assert_eq!(find_node(&s, 5, &nodes, &asked).as_deref(), Some("own:5"));
    }

    #[test]
    fn the_facade_asks_all_trees_only_without_a_name() {
        let s = set(&["a", "b"]);
        let only_b = |tree: &str| (tree == "b").then_some(1);
        assert_eq!(s.ask("", only_b), Some(1));
        assert_eq!(s.ask("B", only_b), Some(1));
        assert_eq!(s.ask("a", only_b), None);
    }

    #[test]
    fn a_named_tree_is_found_without_case() {
        // FindAnimationTree (0x005485E0) compares each tree's name with EqualsNoCase: any case finds the tree.
        let s = set(&["stance", "combat"]);
        let name = |tree: &str| Some(tree.to_owned());
        assert_eq!(s.ask("COMBAT", name).as_deref(), Some("combat"));
        assert_eq!(s.ask("Stance", name).as_deref(), Some("stance"));
    }

    #[test]
    fn a_tree_name_the_set_lacks_reaches_no_tree() {
        // FindAnimationTree answers null and StopAnimationNode returns at 0x00546EBE without touching a tree.
        let s = set(&["stance", "combat"]);
        let reached = std::cell::Cell::new(false);
        let ask = |_: &str| {
            reached.set(true);
            Some(())
        };
        assert_eq!(s.ask("ambient", ask), None);
        assert!(!reached.get());
    }

    #[test]
    fn a_named_tree_is_the_only_one_asked_even_when_it_lacks_the_node() {
        // The tree found is the one StopNode is called on (0x00546ED6), once: no other tree is tried after it.
        let s = set(&["stance", "combat"]);
        let asked = std::cell::RefCell::new(Vec::new());
        let only_combat_has_it = |tree: &str| {
            asked.borrow_mut().push(tree.to_owned());
            (tree == "combat").then_some(())
        };
        assert_eq!(s.ask("stance", only_combat_has_it), None);
        assert_eq!(*asked.borrow(), ["stance"]);
    }

    /// `ModelAnimationTree::GetClipLength`'s (0x00813E60) answer for a node its tree lacks, in seconds: the -1.0 that
    /// `GetNodeLengthByName` (0x00A5EE50) turns into `MISSING_NODE_MS`.
    const MISSING: f32 = crate::game::cast::MISSING_NODE_MS as f32 / 1000.0;

    /// `Object::GetClipLength` (0x00547210) over `s`: `ask`, each tree answering its length for `node` from `clips`
    /// (tree, node, seconds), and -1.0 where no tree answers. Records the trees asked, in order.
    fn get_clip_length(
        s: &TreeSet,
        tree: &str,
        node: &str,
        clips: &[(&str, &str, f32)],
        asked: &std::cell::RefCell<Vec<String>>,
    ) -> f32 {
        s.ask(tree, |t| {
            asked.borrow_mut().push(t.to_owned());
            clips.iter().find(|c| c.0 == t && c.1 == node).map(|c| c.2)
        })
        .unwrap_or(MISSING)
    }

    /// 0x00547227..0x0054724F: a named tree alone is asked and its answer is the length, -1.0 where it lacks the node,
    /// though another tree has it.
    #[test]
    fn get_clip_length_0x00547210_asks_only_the_named_tree() {
        let s = set(&["stance", "combat"]);
        let clips = [
            ("stance", "idle", 2.0),
            ("combat", "idle", 3.0),
            ("combat", "swing", 1.5),
        ];
        let asked = std::cell::RefCell::new(Vec::new());
        assert_eq!(get_clip_length(&s, "combat", "idle", &clips, &asked), 3.0);
        assert_eq!(*asked.borrow(), ["combat"]);
        asked.borrow_mut().clear();
        assert_eq!(get_clip_length(&s, "stance", "swing", &clips, &asked), MISSING);
        assert_eq!(*asked.borrow(), ["stance"]);
    }

    /// 0x0054722D: `FindAnimationTree` (0x005485E0) compares names with `EqualsNoCase` (0x0054861C).
    #[test]
    fn get_clip_length_0x00547210_finds_the_named_tree_without_case() {
        let s = set(&["stance", "combat"]);
        let clips = [("combat", "idle", 3.0)];
        let asked = std::cell::RefCell::new(Vec::new());
        assert_eq!(get_clip_length(&s, "CoMbAt", "idle", &clips, &asked), 3.0);
        assert_eq!(*asked.borrow(), ["combat"]);
    }

    /// 0x00547231: no tree of that name, no tree asked, and the -1.0 stored at 0x0054721F is the answer.
    #[test]
    fn get_clip_length_0x00547210_a_named_tree_the_model_lacks_is_minus_one() {
        let s = set(&["stance", "combat"]);
        let clips = [("stance", "idle", 2.0), ("combat", "idle", 3.0)];
        let asked = std::cell::RefCell::new(Vec::new());
        assert_eq!(get_clip_length(&s, "ambient", "idle", &clips, &asked), MISSING);
        assert!(asked.borrow().is_empty());
    }

    /// 0x0054725E, 0x005472C7: with an empty name the trees are asked from index 0 in the set's order.
    #[test]
    fn get_clip_length_0x00547210_empty_name_asks_in_list_order() {
        let mut s = set(&["a", "b", "c"]);
        s.move_tree("c", 0);
        let asked = std::cell::RefCell::new(Vec::new());
        assert_eq!(get_clip_length(&s, "", "idle", &[], &asked), MISSING);
        assert_eq!(*asked.borrow(), ["c", "a", "b"]);
    }

    /// 0x00547284..0x0054728D: the first tree that answers wins, and no later tree is asked.
    #[test]
    fn get_clip_length_0x00547210_empty_name_stops_at_the_first_answer() {
        let s = set(&["a", "b", "c"]);
        let clips = [("b", "idle", 2.0), ("c", "idle", 3.0)];
        let asked = std::cell::RefCell::new(Vec::new());
        assert_eq!(get_clip_length(&s, "", "idle", &clips, &asked), 2.0);
        assert_eq!(*asked.borrow(), ["a", "b"]);
    }

    /// 0x0054728D not taken while the answer is -1.0: a tree lacking the node passes on to the next.
    #[test]
    fn get_clip_length_0x00547210_empty_name_passes_a_missing_node_on() {
        let s = set(&["a", "b"]);
        let clips = [("a", "walk", 1.0), ("b", "idle", 0.5)];
        let asked = std::cell::RefCell::new(Vec::new());
        assert_eq!(get_clip_length(&s, "", "idle", &clips, &asked), 0.5);
        assert_eq!(*asked.borrow(), ["a", "b"]);
    }

    /// 0x00547269, 0x00547278 to 0x005472CC: no tree has the node, or there are no trees: -1.0.
    #[test]
    fn get_clip_length_0x00547210_empty_name_with_no_answer_is_minus_one() {
        let asked = std::cell::RefCell::new(Vec::new());
        let clips = [("a", "walk", 1.0)];
        assert_eq!(get_clip_length(&set(&["a", "b"]), "", "idle", &clips, &asked), MISSING);
        assert_eq!(*asked.borrow(), ["a", "b"]);
        asked.borrow_mut().clear();
        assert_eq!(
            get_clip_length(&TreeSet::default(), "", "idle", &clips, &asked),
            MISSING
        );
        assert!(asked.borrow().is_empty());
        assert_eq!(MISSING, -1.0);
    }

    /// 0x00813E82: `FindNode` answers -1, and the -1.0 of 0x00AE2E00 stored at 0x00813E61 is returned untouched.
    #[test]
    fn model_animation_tree_get_clip_length_0x00813e60_no_node_is_minus_one() {
        assert_eq!(model_animation_tree_get_clip_length(None), -1.0);
        assert_eq!(model_animation_tree_get_clip_length(None), NO_CLIP_LENGTH);
    }

    /// 0x00813EB1..0x00813EB6: the found entry's answer (`Entry::GetClipLength` 0x00811CE0) is the answer, unchanged:
    /// a length, zero, and the entry's own -1.0 where it holds no clip.
    #[test]
    fn model_animation_tree_get_clip_length_0x00813e60_a_found_node_answers_its_entrys_length() {
        assert_eq!(model_animation_tree_get_clip_length(Some(2.267)), 2.267);
        assert_eq!(model_animation_tree_get_clip_length(Some(0.0)), 0.0);
        assert_eq!(model_animation_tree_get_clip_length(Some(-1.0)), -1.0);
    }

    /// 0x00813EFA: `FindNode` answers -1, and IsAdditive returns false with its out byte unwritten: no answer.
    #[test]
    fn model_animation_tree_is_additive_0x00813ee0_no_node_answers_nothing() {
        assert_eq!(model_animation_tree_is_additive(None), None);
    }

    /// 0x00813F2C, 0x00813F3E: a found node's additive clip answers true, the out its +0x2D byte.
    #[test]
    fn model_animation_tree_is_additive_0x00813ee0_an_additive_clip_is_additive() {
        assert_eq!(model_animation_tree_is_additive(Some(Some(true))), Some(true));
    }

    /// 0x00813F3E: a found node whose clip is not additive is still found, its out false.
    #[test]
    fn model_animation_tree_is_additive_0x00813ee0_a_clip_not_additive_is_found_and_false() {
        assert_eq!(model_animation_tree_is_additive(Some(Some(false))), Some(false));
    }

    /// 0x00813F2E, 0x00813F5C: an entry holding no clip is found, its out written 0.
    #[test]
    fn model_animation_tree_is_additive_0x00813ee0_an_entry_without_a_clip_is_found_and_false() {
        assert_eq!(model_animation_tree_is_additive(Some(None)), Some(false));
    }

    /// 0x00813F8A: `FindNode` answers -1, and IsOverride returns false with its out byte unwritten: no answer.
    #[test]
    fn model_animation_tree_is_override_0x00813f70_no_node_answers_nothing() {
        assert_eq!(model_animation_tree_is_override(None), None);
    }

    /// 0x00813FBC, 0x00813FCE: a found node's overriding clip answers true, the out its +0x2C byte.
    #[test]
    fn model_animation_tree_is_override_0x00813f70_an_override_clip_overrides() {
        assert_eq!(model_animation_tree_is_override(Some(Some(true))), Some(true));
    }

    /// 0x00813FCE: a found node whose clip does not override is still found, its out false.
    #[test]
    fn model_animation_tree_is_override_0x00813f70_a_clip_not_override_is_found_and_false() {
        assert_eq!(model_animation_tree_is_override(Some(Some(false))), Some(false));
    }

    /// 0x00813FBE, 0x00813FEC: an entry holding no clip is found, its out written 0.
    #[test]
    fn model_animation_tree_is_override_0x00813f70_an_entry_without_a_clip_is_found_and_false() {
        assert_eq!(model_animation_tree_is_override(Some(None)), Some(false));
    }

    /// `Object::GetClipLength` (0x00547210) goes on to its next tree while a tree answers -1.0 (0x0054728D), and
    /// `GetNodeLengthByName` (0x00A5EE50) multiplies the answer by 1000 (0x00A5EEA0): a missing node is
    /// `MISSING_NODE_MS`.
    #[test]
    fn model_animation_tree_get_clip_length_0x00813e60_missing_is_what_its_callers_read() {
        let lengths = [None, Some(1.5), Some(3.0)];
        let first = lengths
            .iter()
            .map(|&entry| model_animation_tree_get_clip_length(entry))
            .find(|&seconds| seconds != NO_CLIP_LENGTH);
        assert_eq!(first, Some(1.5));
        let ms = model_animation_tree_get_clip_length(None) * crate::ai::ai_slice::MS_PER_SECOND;
        assert_eq!(ms as i32, crate::game::cast::MISSING_NODE_MS);
    }
}

/// The contracts of the ability chain's animation functions: `CCCreature::SetCombatTrees` (0x006A7F30), `CSSubActionHandler::SetWeaponState`
/// (0x007A4F90), through core's public API.
#[cfg(test)]
mod ability_animation_tests {
    use crate::animation::body_overlay::{Slot0, slot0_weight, slot1_weight};
    use crate::animation::look_at::Switches;
    use crate::animation::trees::{APPLY, AppearanceTrees, TreeSet};
    use crate::game::performing::combat_trees_replay;

    /// The trees of a humanoid with an ambient override tree, built as `BuildModel` loads them (0x006BDC70).
    fn humanoid() -> (AppearanceTrees, TreeSet) {
        let a = AppearanceTrees {
            model: "humanoid.anb".into(),
            ambient: "amb.anb".into(),
            movement: "movement.anb".into(),
            combat_model: "combat_humanoid.anb".into(),
            combat_move: "combat_movement.anb".into(),
            overlay: "humanoid_overlay.anb".into(),
            override_tree: String::new(),
        };
        let set = TreeSet::for_appearance(&a, false, &|_| false);
        (a, set)
    }

    /// 0x006A8171 (the swap, on or off), 0x006A818B and 0x006A8194 (off: the ModelTree then the ambient tree first), 0x006A81BC
    /// (on: the ambient tree last) and 0x006A823C (on: each active mode's BlendTree first): the order the trees are searched in.
    /// On, the CombatModelTree takes the ModelTree's place at the front; off, the ModelTree and the ambient tree are in front.
    #[test]
    fn set_combat_trees_orders_the_trees_0x006a8171() {
        let (a, mut set) = humanoid();
        let order = |set: &TreeSet| set.names().map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(
            order(&set),
            [
                "humanoid",
                "amb",
                "movement",
                "combat_humanoid",
                "combat_movement",
                "humanoid_overlay"
            ]
        );
        set.set_combat_trees(true, &a, &[]);
        assert_eq!(
            order(&set),
            [
                "combat_humanoid",
                "movement",
                "humanoid",
                "combat_movement",
                "humanoid_overlay",
                "amb"
            ]
        );
        // A mode's tree is put first, over the combat trees; the last mode of the list is the very first.
        let mut modes = set.clone();
        modes.apply(APPLY, "mode_a.anb", None);
        modes.apply(APPLY, "mode_b.anb", None);
        modes.set_combat_trees(true, &a, &["mode_a.anb".into(), "mode_b.anb".into()]);
        assert_eq!(&order(&modes)[..3], ["mode_b", "mode_a", "combat_humanoid"]);
        // Off: the ModelTree and the ambient tree in front of everything, a mode's tree behind them (0x006A8194).
        modes.set_combat_trees(false, &a, &[]);
        assert_eq!(&order(&modes)[..4], ["amb", "humanoid", "mode_b", "mode_a"]);
        set.set_combat_trees(false, &a, &[]);
        assert_eq!(&order(&set)[..2], ["amb", "humanoid"]);
        // A creature whose appearance has no ModelTree or no CombatModelTree has no trees to move (0x006A8113).
        let before = order(&set);
        set.set_combat_trees(true, &AppearanceTrees::default(), &[]);
        assert_eq!(order(&set), before);
    }

    /// 0x00A5E090 (`SwapTreesIfOutOfOrder`) and 0x00A60980 (`MoveTreeBefore`), the primitives of the above: a swap only where the
    /// second is first of the two, a move only where the tree is behind the one it goes before; a tree the set lacks, nothing.
    #[test]
    fn the_tree_list_moves_0x00a60980() {
        let mut set = TreeSet::default();
        for t in ["a", "b", "c", "d"] {
            set.add(t);
        }
        let order = |set: &TreeSet| set.names().map(str::to_owned).collect::<Vec<_>>();
        set.swap_trees_if_out_of_order("d", "a");
        assert_eq!(order(&set), ["d", "b", "c", "a"]);
        set.swap_trees_if_out_of_order("d", "a");
        assert_eq!(order(&set), ["d", "b", "c", "a"], "already in order");
        set.move_tree_before("a", "b");
        assert_eq!(order(&set), ["d", "a", "b", "c"]);
        set.move_tree_before("a", "c");
        assert_eq!(order(&set), ["d", "a", "b", "c"], "a is already before c");
        set.move_tree_before("zz", "b");
        set.move_tree_before("b", "zz");
        assert_eq!(order(&set), ["d", "a", "b", "c"]);
    }

    /// 0x006A82DA: the current animation is played again where the root tree of its clip changed, compared without case; a
    /// tree that did not change (or an animation with no tree before and after) is not played again, 0x006A8113 and 0x006A827F
    /// reading a null name as empty. The replay's blend rate is 2.5 (0x006A8301, `Play(anim, 1.0, 2.5, 1)`).
    #[test]
    fn set_combat_trees_replays_where_the_root_tree_changed_0x006a82da() {
        assert!(combat_trees_replay(Some("combat_humanoid"), Some("humanoid")));
        assert!(!combat_trees_replay(Some("Humanoid"), Some("humanoid")));
        // 0x006A8113 taken (null before), 0x006A827F not taken (null after): both empty.
        assert!(!combat_trees_replay(None, None));
        assert!(combat_trees_replay(None, Some("humanoid")));
    }

    /// 0x006A7FA8 and 0x006A7FB9: both body overlay slots are asked again at 3.0 after 0x006A7F97 (`SetCombatSpeed` 0x00A631D0) with
    /// `CCCreature` +0xB29 (the combat flag it writes) set, which gives each 0: a woman in armour and a man through slot 1 lose their overlay in combat.
    #[test]
    fn set_combat_trees_asks_the_body_overlay_again_0x006a7f97() {
        let armour = |flag_b29: bool| Slot0 {
            human_female: true,
            flag_b29,
            chest: Some(crate::animation::body_overlay::ChestItem {
                armour_class: 12,
                row_named: false,
            }),
            global_13: 0.1,
        };
        assert_eq!(slot0_weight(&armour(false)), 0.2);
        assert_eq!(slot0_weight(&armour(true)), 0.0);
        assert_eq!(slot1_weight(true, true, false, 0.2), 0.2);
        assert_eq!(slot1_weight(true, true, true, 0.2), 0.0);
    }

    /// `PlayOverlayAnimation` (0x00696B50, force 0): declined only while its own row's layer has weight (0x00696B99), whatever the
    /// other row does; a clip that has not run yet has none.
    #[test]
    fn play_overlay_animation_0x00696b99_declines_only_its_own_row_with_weight() {
        use crate::game::performing::overlay_blocked;
        // Drawing: the draw's clip (108) under way and run a while declines a second draw.
        assert!(overlay_blocked(Some((108, 0.1)), true));
        // The sheathe's clip under way does not stop a draw, nor the draw's a sheathe.
        assert!(!overlay_blocked(Some((109, 0.1)), true));
        assert!(!overlay_blocked(Some((108, 0.1)), false));
        // Its layer starts at weight 0, and none under way is none.
        assert!(!overlay_blocked(Some((108, 0.0)), true));
        assert!(!overlay_blocked(None, true));
    }

    /// 0x006A7FCA: the LookAt's bytes: the body (+0xA) stored 0 whatever it was (0x006A7FC7), the eyes and head (+8, +9) 0 in combat
    /// and 1 out of it.
    #[test]
    fn set_combat_trees_sets_the_look_at_bytes_0x006a7fca() {
        let mut s = Switches::default();
        s.primary[2] = true;
        s.set_parts_for_combat(true);
        assert_eq!(s.primary, [false, false, false]);
        s.set_parts_for_combat(false);
        assert_eq!(s.primary, [true, true, false]);
    }

    /// A set of the trees named, in that order.
    fn set_of(names: &[&str]) -> TreeSet {
        let mut set = TreeSet::default();
        for n in names {
            set.add(n);
        }
        set
    }

    fn order(set: &TreeSet) -> Vec<String> {
        set.names().map(str::to_owned).collect()
    }

    fn trees(model: &str, combat_model: &str, ambient: &str) -> AppearanceTrees {
        AppearanceTrees {
            model: model.into(),
            combat_model: combat_model.into(),
            ambient: ambient.into(),
            ..AppearanceTrees::default()
        }
    }

    /// 0x006A7FA8 and 0x006A7FB9: the combat switch asks the overlay again at 3.0 (the float at 0x00AE7130), so the weight the
    /// combat flag takes away fades at that rate, not at the 0.05 another ask fades at.
    #[test]
    fn set_combat_trees_fades_the_overlay_at_its_blend_0x006a7fa8() {
        use crate::animation::body_overlay::{BLEND, COMBAT_TREES_BLEND, OverlayAsks, Step};
        let settled = || {
            let mut o = OverlayAsks::default();
            assert_eq!(
                o.ask(0.2, 0.0, false, false),
                Step::Make {
                    weight: 0.2,
                    blend: BLEND
                }
            );
            o.clip_made(true, 0.2, BLEND);
            o.tween.update(100.0);
            assert!((o.tween.weight() - 0.2).abs() < 1e-6);
            o
        };
        let mut combat = settled();
        combat.ask(0.0, 0.0, true, false);
        combat.tween.update(0.05);
        let expected = 0.2 - COMBAT_TREES_BLEND * 0.05;
        assert!(
            (combat.tween.weight() - expected).abs() < 1e-5,
            "{}",
            combat.tween.weight()
        );
        // The same drop with no switch of the flag fades at the ordinary blend.
        let mut plain = settled();
        plain.ask(0.0, 0.0, false, false);
        plain.tween.update(0.05);
        let expected = 0.2 - BLEND * 0.05;
        assert!(
            (plain.tween.weight() - expected).abs() < 1e-5,
            "{}",
            plain.tween.weight()
        );
    }

    /// 0x006A8049 and 0x006A8053: an appearance with no ModelTree, or no CombatModelTree, moves no tree on or off, its
    /// AmbientOverride and modes included.
    #[test]
    fn set_combat_trees_moves_nothing_without_both_trees_0x006a8049() {
        let names = ["x", "humanoid", "combat_humanoid", "amb", "mode"];
        for a in [trees("", "combat_humanoid", "amb"), trees("humanoid", "", "amb")] {
            for on in [true, false] {
                let mut set = set_of(&names);
                set.set_combat_trees(on, &a, &["mode".into()]);
                assert_eq!(order(&set), names, "on {on}, {a:?}");
            }
        }
    }

    /// On: the two trees change places only where the ModelTree is first (0x006A81B3), the AmbientOverride goes last where the
    /// row names one (0x006A81BC), then each mode's BlendTree goes first in the list's order, a mode with none moving nothing
    /// (0x006A8200-0x006A825A).
    #[test]
    fn set_combat_trees_on_swaps_moves_the_ambient_last_and_the_modes_first_0x006a81b3() {
        let a = trees("humanoid", "combat_humanoid", "amb");
        let mut set = set_of(&["humanoid", "amb", "combat_humanoid", "x", "mode_a", "mode_b"]);
        set.set_combat_trees(true, &a, &["mode_a".into(), String::new(), "mode_b".into()]);
        assert_eq!(
            order(&set),
            ["mode_b", "mode_a", "combat_humanoid", "humanoid", "x", "amb"]
        );
        // Already in order, and no AmbientOverride named: nothing moves.
        let names = ["combat_humanoid", "amb", "humanoid", "x"];
        let mut set = set_of(&names);
        set.set_combat_trees(true, &trees("humanoid", "combat_humanoid", ""), &[]);
        assert_eq!(order(&set), names);
    }

    /// Off: the two trees change places only where the CombatModelTree is first (0x006A817D), the ModelTree goes first
    /// (0x006A818B) and the AmbientOverride, where named, in front of it (0x006A819F); the modes are not moved.
    #[test]
    fn set_combat_trees_off_swaps_and_puts_the_model_and_ambient_first_0x006a817d() {
        let a = trees("humanoid", "combat_humanoid", "amb");
        let mut set = set_of(&["mode", "combat_humanoid", "x", "humanoid", "amb"]);
        set.set_combat_trees(false, &a, &["mode".into()]);
        assert_eq!(order(&set), ["amb", "humanoid", "mode", "x", "combat_humanoid"]);
        // No swap where the ModelTree is already before, and no AmbientOverride named.
        let mut set = set_of(&["x", "humanoid", "combat_humanoid", "amb"]);
        set.set_combat_trees(false, &trees("humanoid", "combat_humanoid", ""), &[]);
        assert_eq!(order(&set), ["humanoid", "x", "combat_humanoid", "amb"]);
    }

    /// The names are found with their `.anb` cut off (FUN_004C0F10 with 4, FUN_004C3F90) and without case; a tree the set lacks
    /// moves nowhere.
    #[test]
    fn set_combat_trees_finds_trees_without_anb_or_case_0x006a8081() {
        let mut set = set_of(&["humanoid", "x", "combat_humanoid"]);
        let a = trees("Humanoid.ANB", "COMBAT_humanoid.anb", "absent.anb");
        set.set_combat_trees(true, &a, &["Missing.anb".into()]);
        assert_eq!(order(&set), ["combat_humanoid", "x", "humanoid"]);
        set.set_combat_trees(false, &a, &[]);
        assert_eq!(order(&set), ["humanoid", "x", "combat_humanoid"]);
    }
}

/// The animation set's trees at a draw, a sheathe and an equip: `CCCreature::UpdateWeaponTrees` (0x006A56B0),
/// `ApplyWieldModelTrees` (0x006B78D0) and what feeds them (`RefreshWeaponStyleTrees` 0x006B8D40, `AddWeaponAnimationTrees`
/// 0x006B8E70, `BuildModel` 0x006BDC70).
#[cfg(test)]
mod weapon_tree_tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::commands::{EQUIP_ITEM, UNEQUIP_ITEM};
    use crate::world::properties::TreeOrder;
    use crate::world::{ObjectType, World, creature::DrawnHand, game::Data};
    use std::collections::HashMap;

    /// A few rows of apr_base (table 2) and bitm_base (table 6), by column, as the exe's `GetString` and `GetInt` read them.
    #[derive(Default)]
    struct Cells(HashMap<(i32, String, i32), String>);

    impl Cells {
        fn put(&mut self, table: i32, row: i32, column: &str, value: &str) {
            self.0.insert((table, column.to_owned(), row), value.to_owned());
        }
    }

    impl Data for Cells {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            self.0.get(&(table, column.to_owned(), row))?.parse().ok()
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            self.0.get(&(table, column.to_owned(), row)).cloned()
        }
    }

    const HUMAN: i32 = 15;

    const STAFF: i32 = 20;

    const CHEST: i32 = 60;

    const SWORD: i32 = 30;

    fn data() -> Cells {
        let mut d = Cells::default();
        for (column, tree) in [
            ("ModelTree", "humanoid.anb"),
            ("MovementTree", "movement.anb"),
            ("CombatModelTree", "combat_humanoid.anb"),
            ("CombatMoveTree", "combat_movement.anb"),
            ("OverlayTree", "humanoid_overlay.anb"),
        ] {
            d.put(2, HUMAN, column, tree);
        }
        d.put(6, STAFF, "WieldModel", "Staff.anb");
        d.put(6, STAFF, "WieldModelOverlay", "StaffOverlay.anb");
        d.put(6, STAFF, "EquippableSlots", "3");
        d.put(6, CHEST, "WieldModelOverlay", "ArmourOverlay.anb");
        d.put(6, CHEST, "EquippableSlots", "16");
        d.put(6, SWORD, "EquippableSlots", "3");
        d
    }

    fn none(_: &str) -> bool {
        false
    }

    /// Whether an appearance row whose apr_base CombatModelTree is `name`, read as `CAppearance::IsCombatHumanoid` 0x0069F030 reads it.
    fn humanoid_with(name: &str) -> bool {
        let mut d = Cells::default();
        d.put(TABLE_APPEARANCE, 7, "CombatModelTree", name);
        AppearanceTrees::of(&d, 7).is_combat_humanoid()
    }

    /// 0x0069F0BC: "combat_humanoid" found anywhere in the name makes a combat humanoid.
    #[test]
    fn is_combat_humanoid_0x0069f030_finds_the_name_anywhere() {
        assert!(humanoid_with("combat_humanoid"));
        assert!(humanoid_with("combat_humanoid.anb"));
        assert!(humanoid_with("x_combat_humanoid_y"));
        assert!(humanoid_with("big_combat_humanoid"));
    }

    /// `wstring::find` (0x004C0F70) matches case-sensitively.
    #[test]
    fn is_combat_humanoid_0x0069f030_is_case_sensitive() {
        assert!(!humanoid_with("COMBAT_HUMANOID"));
        assert!(!humanoid_with("Combat_Humanoid.anb"));
    }

    /// 0x0069F063: without the name the answer stays 0.
    #[test]
    fn is_combat_humanoid_0x0069f030_other_names_are_not() {
        assert!(!humanoid_with("c_wolf_combat.anb"));
        assert!(!humanoid_with("combat_humanoi"));
    }

    /// 0x0069F088/0x0069F08E: only table 2's CombatModelTree at the asked row is read.
    #[test]
    fn is_combat_humanoid_0x0069f030_reads_combat_model_tree_of_the_row() {
        let mut d = Cells::default();
        d.put(TABLE_APPEARANCE, 7, "ModelTree", "combat_humanoid.anb");
        d.put(TABLE_APPEARANCE, 7, "CombatMoveTree", "combat_humanoid.anb");
        d.put(TABLE_APPEARANCE, 8, "CombatModelTree", "combat_humanoid.anb");
        d.put(6, 7, "CombatModelTree", "combat_humanoid.anb");
        assert!(!AppearanceTrees::of(&d, 7).is_combat_humanoid());
        assert!(AppearanceTrees::of(&d, 8).is_combat_humanoid());
    }

    /// 0x0069F07D/0x0069F097: no rules or no cell answers false, as does an empty name.
    #[test]
    fn is_combat_humanoid_0x0069f030_unread_or_empty_is_not() {
        assert!(!AppearanceTrees::of(&Cells::default(), 7).is_combat_humanoid());
        assert!(!humanoid_with(""));
    }

    /// The names of a list, in order.
    fn names(set: &TreeSet) -> Vec<&str> {
        set.names().collect()
    }

    /// The row's clip as the animation set finds it: a table of (tree, row) -> clip, the first tree of the list that has the row.
    fn clip<'a>(set: &TreeSet, has: &'a [(&str, i32, &'a str)], row: i32) -> Option<&'a str> {
        set.ask("", |tree| {
            has.iter()
                .find(|(t, r, _)| t.eq_ignore_ascii_case(tree) && *r == row)
                .map(|(_, _, clip)| *clip)
        })
    }

    /// 0x006BDC70 (the seven `LoadAppearanceTree` calls 0x006A1470), 0x006B8E70, 0x006A56B0: a model built has the appearance's
    /// trees in the columns' order, then the weapon set's and the wielded item's after them, the appearance's CombatModelTree and
    /// OverlayTree in front of the wield trees (a sheathe's `UpdateWeaponTrees(0, 0)`).
    #[test]
    fn build_model_trees_0x006bdc70() {
        let d = data();
        let a = AppearanceTrees::of(&d, HUMAN);
        let staff = WieldModel::of(&d, STAFF);
        // A mage with a staff: no weapon set record (-1), the staff's own WieldModel and overlay.
        let set = built_trees(&a, false, &none, false, &[], -1, Some(&staff));
        assert_eq!(
            names(&set),
            [
                "humanoid",
                "movement",
                "combat_humanoid",
                "combat_movement",
                "humanoid_overlay",
                "Staff",
                "StaffOverlay"
            ]
        );
        // A warrior with a sword and shield: the WS set's trees.
        let set = built_trees(&a, false, &none, false, &[], 1, None);
        assert_eq!(names(&set).last(), Some(&"WSOverlay"));
        assert!(names(&set).contains(&"WS"));
        // A creature whose appearance is not a combat humanoid takes no weapon trees.
        let mut beast = AppearanceTrees::of(&d, HUMAN);
        beast.combat_model = "c_wolf_combat.anb".into();
        let set = built_trees(&beast, false, &none, false, &[], 1, None);
        assert!(!names(&set).contains(&"WS"));
    }

    /// 0x006A1470 `LoadAppearanceTree`: a woman's tree is the `_fem` one where the install has it, in the column's place.
    #[test]
    fn load_appearance_tree_takes_the_female_tree_0x006a1470() {
        let a = AppearanceTrees::of(&data(), HUMAN);
        let has = |name: &str| name == "movement_fem.anb";
        assert_eq!(names(&TreeSet::for_appearance(&a, true, &has))[1], "movement_fem");
        assert_eq!(names(&TreeSet::for_appearance(&a, false, &has))[1], "movement");
    }

    /// 0x006A592B and 0x006A5969 (an equip moves the wield trees in front of CombatModelTree and OverlayTree), 0x006A5959 (an
    /// unequip moves those in front of the wield trees): for a row both the wield tree and the appearance's CombatModelTree define
    /// the clip is by drawn against sheathed, not by the combat trees.
    #[test]
    fn update_weapon_trees_orders_the_wield_trees_at_a_draw_and_a_sheathe_0x006a56b0() {
        let d = data();
        let a = AppearanceTrees::of(&d, HUMAN);
        let staff = WieldModel::of(&d, STAFF);
        let wield = WieldTrees::of(-1, Some(&staff));
        let clips = [
            ("combat_humanoid", 100, "unarmed_enter"),
            ("Staff", 100, "staff_enter"),
            ("humanoid_overlay", 108, "plain_equip"),
            ("StaffOverlay", 108, "staff_equip"),
        ];
        for combat in [false, true] {
            let mut set = built_trees(&a, false, &none, combat, &[], -1, Some(&staff));
            // Sheathed (the build's `UpdateWeaponTrees(0, 0)`): the creature's own clip, in combat or not.
            assert_eq!(clip(&set, &clips, 100), Some("unarmed_enter"));
            assert_eq!(clip(&set, &clips, 108), Some("plain_equip"));
            // A draw: the staff's, even out of combat.
            set.update_weapon_trees(true, &a, &wield);
            assert_eq!(clip(&set, &clips, 100), Some("staff_enter"));
            assert_eq!(clip(&set, &clips, 108), Some("staff_equip"));
            // A sheathe with the combat trees still on: the creature's own again (0x006A5959).
            set.update_weapon_trees(false, &a, &wield);
            assert_eq!(clip(&set, &clips, 100), Some("unarmed_enter"));
            assert_eq!(clip(&set, &clips, 108), Some("plain_equip"));
        }
    }

    /// 0x006A5765, 0x006A5784, 0x006A57C7, 0x006A5832, 0x006A5851, 0x006A5894: the record's wield trees where it has names, else
    /// the main hand item's WieldModel and WieldModelOverlay where it has an item with those names, else none.
    #[test]
    fn update_weapon_trees_picks_the_wield_trees_0x006a5765() {
        let d = data();
        let staff = WieldModel::of(&d, STAFF);
        let sword = WieldModel::of(&d, SWORD);
        assert_eq!(WieldTrees::of(0, Some(&staff)).tree, "OW.anb");
        assert_eq!(WieldTrees::of(0, Some(&staff)).overlay, "OWOverlay.anb");
        assert_eq!(WieldTrees::of(-1, Some(&staff)).tree, "Staff.anb");
        assert_eq!(WieldTrees::of(-1, Some(&staff)).overlay, "StaffOverlay.anb");
        // An item whose cells are empty gives none (0x006A57C7, 0x006A5894 taken), and no item none (0x006A5784, 0x006A5851).
        assert_eq!(WieldTrees::of(-1, Some(&sword)), WieldTrees::default());
        assert_eq!(WieldTrees::of(-1, None), WieldTrees::default());
    }

    /// A set of the trees named, in that order.
    fn set_of(list: &[&str]) -> TreeSet {
        let mut set = TreeSet::default();
        for name in list {
            set.add(name);
        }
        set
    }

    fn humanoid() -> AppearanceTrees {
        AppearanceTrees {
            model: "humanoid.anb".into(),
            combat_model: "combat_humanoid.anb".into(),
            overlay: "humanoid_overlay.anb".into(),
            ..AppearanceTrees::default()
        }
    }

    fn wield(tree: &str, overlay: &str) -> WieldTrees {
        WieldTrees {
            tree: tree.into(),
            overlay: overlay.into(),
        }
    }

    /// 0x006A58BE..0x006A58EB: 3 and 5 the main hand, 4 and 6 the off hand, any other id (the refresh's 0) both.
    #[test]
    fn update_weapon_trees_0x006a56b0_event_hand() {
        use crate::world::creature::event_hand;
        assert_eq!(event_hand(3), DrawnHand::Main);
        assert_eq!(event_hand(5), DrawnHand::Main);
        assert_eq!(event_hand(4), DrawnHand::Off);
        assert_eq!(event_hand(6), DrawnHand::Off);
        for other in [0, 1, 2, 7, -1] {
            assert_eq!(event_hand(other), DrawnHand::Both);
        }
    }

    /// 0x006A5917 and 0x006A5945: a draw sets the hands' byte to 1 and a sheathe to 0, whatever the trees; both hands for `Both`.
    #[test]
    fn update_weapon_trees_0x006a56b0_sets_the_drawn_bytes() {
        let mut w = World::default();
        let module = w.module();
        let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        crate::world::creature::update_weapon_trees(w.get_mut(c).unwrap(), true, DrawnHand::Both);
        let o = w.get(c).unwrap();
        assert!(crate::world::creature::hand_drawn(o, true) && crate::world::creature::hand_drawn(o, false));
        crate::world::creature::update_weapon_trees(w.get_mut(c).unwrap(), false, DrawnHand::Off);
        let o = w.get(c).unwrap();
        assert!(crate::world::creature::hand_drawn(o, true) && !crate::world::creature::hand_drawn(o, false));
        crate::world::creature::update_weapon_trees(w.get_mut(c).unwrap(), false, DrawnHand::Both);
        let o = w.get(c).unwrap();
        assert!(!crate::world::creature::hand_drawn(o, true) && !crate::world::creature::hand_drawn(o, false));
    }

    /// 0x006A592B then 0x006A5969: at a draw the wield tree goes in front of CombatModelTree, the wield overlay in front of
    /// OverlayTree; the ModelTree is not moved.
    #[test]
    fn update_weapon_trees_0x006a56b0_draw_moves_the_wield_trees_in_front() {
        let mut set = set_of(&["humanoid", "combat_humanoid", "humanoid_overlay", "WS", "WSOverlay"]);
        set.update_weapon_trees(true, &humanoid(), &wield("WS.anb", "WSOverlay.anb"));
        assert_eq!(
            names(&set),
            ["humanoid", "WS", "combat_humanoid", "WSOverlay", "humanoid_overlay"]
        );
    }

    /// 0x006A5959 then 0x006A5969: at a sheathe CombatModelTree goes in front of the wield tree, OverlayTree in front of the wield
    /// overlay.
    #[test]
    fn update_weapon_trees_0x006a56b0_sheathe_moves_the_appearance_trees_in_front() {
        let mut set = set_of(&["humanoid", "WS", "combat_humanoid", "WSOverlay", "humanoid_overlay"]);
        set.update_weapon_trees(false, &humanoid(), &wield("WS.anb", "WSOverlay.anb"));
        assert_eq!(
            names(&set),
            ["humanoid", "combat_humanoid", "WS", "humanoid_overlay", "WSOverlay"]
        );
    }

    /// `MoveTreeBefore` (0x00A60980): a tree already in front, a tree the set lacks, or an empty wield name moves nothing.
    #[test]
    fn update_weapon_trees_0x006a56b0_moves_nothing_already_in_place_or_missing() {
        let order = ["humanoid", "WS", "combat_humanoid", "WSOverlay", "humanoid_overlay"];
        let mut set = set_of(&order);
        set.update_weapon_trees(true, &humanoid(), &wield("WS.anb", "WSOverlay.anb"));
        assert_eq!(names(&set), order);
        let order = ["humanoid", "combat_humanoid", "humanoid_overlay", "WS"];
        let mut set = set_of(&order);
        set.update_weapon_trees(true, &humanoid(), &wield("", ""));
        set.update_weapon_trees(false, &humanoid(), &wield("", ""));
        set.update_weapon_trees(true, &humanoid(), &wield("TW.anb", "TWOverlay.anb"));
        assert_eq!(names(&set), order);
    }

    /// The weapon set records' trees (+4, +0x20): OW, WS, TW, DW, and the none record's (-1) empty names.
    #[test]
    fn update_weapon_trees_0x006a56b0_record_trees() {
        assert_eq!(WieldTrees::of(0, None), wield("OW.anb", "OWOverlay.anb"));
        assert_eq!(WieldTrees::of(1, None), wield("WS.anb", "WSOverlay.anb"));
        assert_eq!(WieldTrees::of(2, None), wield("TW.anb", "TWOverlay.anb"));
        assert_eq!(WieldTrees::of(3, None), wield("DW.anb", "DWOverlay.anb"));
        assert_eq!(WieldTrees::of(-1, None), wield("", ""));
    }

    /// 0x006A57C7 and 0x006A5894: each empty record name takes the item's own column, by itself, where that is not empty; a
    /// record that names its trees keeps them.
    #[test]
    fn update_weapon_trees_0x006a56b0_item_fills_each_empty_name() {
        let item = |tree: &str, overlay: &str| WieldModel {
            tree: tree.into(),
            overlay: overlay.into(),
            equippable_slots: 0,
        };
        assert_eq!(WieldTrees::of(-1, Some(&item("", "X.anb"))), wield("", "X.anb"));
        assert_eq!(WieldTrees::of(-1, Some(&item("Y.anb", ""))), wield("Y.anb", ""));
        assert_eq!(
            WieldTrees::of(1, Some(&item("Y.anb", "X.anb"))),
            wield("WS.anb", "WSOverlay.anb")
        );
        // Read from bitm_base (table 6) by the item's base row.
        let mut d = Cells::default();
        d.put(TABLE_ITEMS, 9, "WieldModel", "Mace.anb");
        d.put(TABLE_ITEMS, 9, "WieldModelOverlay", "MaceOverlay.anb");
        assert_eq!(
            WieldTrees::of(-1, Some(&WieldModel::of(&d, 9))),
            wield("Mace.anb", "MaceOverlay.anb")
        );
    }

    /// +0x28 and +0x44: the appearance's CombatModelTree and OverlayTree of its apr_base row are the trees moved, not its ModelTree.
    #[test]
    fn update_weapon_trees_0x006a56b0_moves_the_rows_combat_and_overlay_trees() {
        let mut d = Cells::default();
        d.put(TABLE_APPEARANCE, 4, "ModelTree", "body.anb");
        d.put(TABLE_APPEARANCE, 4, "CombatModelTree", "fight.anb");
        d.put(TABLE_APPEARANCE, 4, "OverlayTree", "layer.anb");
        let a = AppearanceTrees::of(&d, 4);
        let mut set = set_of(&["body", "fight", "layer", "OW", "OWOverlay"]);
        set.update_weapon_trees(true, &a, &wield("OW.anb", "OWOverlay.anb"));
        assert_eq!(names(&set), ["body", "OW", "fight", "OWOverlay", "layer"]);
    }

    /// 0x006A58D0..0x006A58DF (the event's hand: 3 and 5 the main, 4 and 6 the off, any other both), 0x006A590D (the byte set before
    /// the trees move), and the order a draw asks the set to move its trees in: an event is a draw at 3 and 4.
    #[test]
    fn update_weapon_trees_sets_the_hands_and_asks_for_the_move_0x006a590d() {
        let mut w = World::default();
        let module = w.module();
        let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        let orders = |w: &mut World| std::mem::take(&mut w.get_mut(c).unwrap().creature.tree_orders);
        crate::world::creature::equip_animation_event(w.get_mut(c).unwrap(), 3);
        assert!(
            crate::world::creature::hand_drawn(w.get(c).unwrap(), true)
                && !crate::world::creature::hand_drawn(w.get(c).unwrap(), false)
        );
        assert_eq!(orders(&mut w), [TreeOrder::WeaponTrees { equip: true }]);
        crate::world::creature::equip_animation_event(w.get_mut(c).unwrap(), 4);
        crate::world::creature::equip_animation_event(w.get_mut(c).unwrap(), 5);
        assert!(
            !crate::world::creature::hand_drawn(w.get(c).unwrap(), true)
                && crate::world::creature::hand_drawn(w.get(c).unwrap(), false)
        );
        assert_eq!(
            orders(&mut w),
            [
                TreeOrder::WeaponTrees { equip: true },
                TreeOrder::WeaponTrees { equip: false }
            ]
        );
        crate::world::creature::update_weapon_trees(w.get_mut(c).unwrap(), false, DrawnHand::Both);
        assert!(!crate::world::creature::hand_drawn(w.get(c).unwrap(), false));
        assert_eq!(orders(&mut w), [TreeOrder::WeaponTrees { equip: false }]);
    }

    /// 0x006A6640 (`RefreshWieldedWeapons`): after an item changes, a creature drawn keeps its weapons for a slot outside the hands
    /// and has them raised again (events 3 and 4: two draws of the trees), and any other goes to sheathed (`UpdateWeaponTrees(0, 0)`:
    /// one sheathe of the trees).
    #[test]
    fn refresh_wielded_weapons_asks_the_trees_0x006a6640() {
        let mut w = World::default();
        let module = w.module();
        let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        let orders = |w: &mut World| std::mem::take(&mut w.get_mut(c).unwrap().creature.tree_orders);
        crate::world::creature::equip_animation_event(w.get_mut(c).unwrap(), 3);
        orders(&mut w);
        crate::world::creature::refresh_wielded_weapons(w.get_mut(c).unwrap(), 4);
        assert_eq!(
            orders(&mut w),
            [
                TreeOrder::WeaponTrees { equip: true },
                TreeOrder::WeaponTrees { equip: true }
            ]
        );
        crate::world::creature::refresh_wielded_weapons(w.get_mut(c).unwrap(), 0);
        assert_eq!(orders(&mut w), [TreeOrder::WeaponTrees { equip: false }]);
        assert!(!crate::world::creature::weapons_drawn(w.get(c).unwrap()));
    }

    /// A creature with the weapon set record and drawn hands given, and its tree orders cleared.
    fn armed(record: i32, main: bool, off: bool) -> (World, u32) {
        let mut w = World::default();
        let module = w.module();
        let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        o.state.insert(crate::world::creature::WEAPON_RECORD, record);
        crate::world::creature::set_weapons_drawn(o, main, DrawnHand::Main);
        crate::world::creature::set_weapons_drawn(o, off, DrawnHand::Off);
        o.creature.tree_orders.clear();
        (w, c)
    }

    /// 0x006A6669, 0x006A6672: drawn weapons and a slot outside the hands raise EquipR then EquipL: both hands drawn, two draws.
    #[test]
    fn refresh_wielded_weapons_0x006a6640_redraws_for_a_slot_outside_the_hands() {
        for slot in [2, 3, 4, 10] {
            let (mut w, c) = armed(1, true, true);
            crate::world::creature::refresh_wielded_weapons(w.get_mut(c).unwrap(), slot);
            let o = w.get(c).unwrap();
            assert!(crate::world::creature::hand_drawn(o, true) && crate::world::creature::hand_drawn(o, false));
            assert_eq!(
                o.creature.tree_orders,
                [
                    TreeOrder::WeaponTrees { equip: true },
                    TreeOrder::WeaponTrees { equip: true }
                ]
            );
        }
    }

    /// 0x006A6654, 0x006A6659 -> 0x006A6685: drawn weapons and a hand's slot (0 or 1) sheathe both hands, one sheathe of the trees.
    #[test]
    fn refresh_wielded_weapons_0x006a6640_sheathes_for_a_hand_slot() {
        for slot in [0, 1] {
            let (mut w, c) = armed(1, true, true);
            crate::world::creature::refresh_wielded_weapons(w.get_mut(c).unwrap(), slot);
            let o = w.get(c).unwrap();
            assert!(!crate::world::creature::hand_drawn(o, true) && !crate::world::creature::hand_drawn(o, false));
            assert_eq!(o.creature.tree_orders, [TreeOrder::WeaponTrees { equip: false }]);
        }
    }

    /// 0x006A6663: weapons not drawn sheathe both hands for any slot, a hand drawn alone under WS (1) or DW (3) included.
    #[test]
    fn refresh_wielded_weapons_0x006a6640_sheathes_when_not_drawn() {
        for record in [1, 3] {
            for slot in [0, 1, 4] {
                let (mut w, c) = armed(record, true, false);
                crate::world::creature::refresh_wielded_weapons(w.get_mut(c).unwrap(), slot);
                let o = w.get(c).unwrap();
                assert!(!crate::world::creature::hand_drawn(o, true) && !crate::world::creature::hand_drawn(o, false));
                assert_eq!(o.creature.tree_orders, [TreeOrder::WeaponTrees { equip: false }]);
            }
        }
        let (mut w, c) = armed(-1, false, false);
        crate::world::creature::refresh_wielded_weapons(w.get_mut(c).unwrap(), 4);
        assert_eq!(
            w.get(c).unwrap().creature.tree_orders,
            [TreeOrder::WeaponTrees { equip: false }]
        );
    }

    /// 0x006A6649: drawn is judged by the record as the item change left it: the main hand alone is drawn for OW (0) and TW (2),
    /// so the hands are drawn again, but not for WS (1), so they are sheathed.
    #[test]
    fn refresh_wielded_weapons_0x006a6640_judges_drawn_by_the_record_now() {
        for record in [0, 2] {
            let (mut w, c) = armed(record, true, false);
            crate::world::creature::refresh_wielded_weapons(w.get_mut(c).unwrap(), 4);
            let o = w.get(c).unwrap();
            assert!(crate::world::creature::hand_drawn(o, true) && crate::world::creature::hand_drawn(o, false));
        }
        let (mut w, c) = armed(1, true, false);
        crate::world::creature::refresh_wielded_weapons(w.get_mut(c).unwrap(), 4);
        assert!(!crate::world::creature::hand_drawn(w.get(c).unwrap(), true));
    }

    /// An item's bitm_base wield cells, as plain values.
    fn item_wield(tree: &str, overlay: &str, equippable_slots: i32) -> WieldModel {
        WieldModel {
            tree: tree.into(),
            overlay: overlay.into(),
            equippable_slots,
        }
    }

    /// 0x006B790E: a creature that is no humanoid gets nothing, whatever the item's rows name, bit 0x10 or not.
    #[test]
    fn apply_wield_model_trees_not_a_humanoid_does_nothing_0x006b790e() {
        for slots in [0, 3, 0x10, 0x13] {
            assert_eq!(
                apply_wield_model_trees(false, &item_wield("W.anb", "WO.anb", slots)),
                WieldApplied::default()
            );
        }
    }

    /// 0x006B7947: the WieldModel tree is applied first where it has a name; an empty one applies nothing for it.
    #[test]
    fn apply_wield_model_trees_applies_the_wield_model_where_named_0x006b7947() {
        assert_eq!(
            apply_wield_model_trees(true, &item_wield("W.anb", "", 3)).trees,
            ["W.anb"]
        );
        assert_eq!(
            apply_wield_model_trees(true, &item_wield("", "WO.anb", 3)).trees,
            ["WO.anb"]
        );
        assert_eq!(
            apply_wield_model_trees(true, &item_wield("", "", 3)),
            WieldApplied::default()
        );
    }

    /// 0x006B79BB: EquippableSlots bit 0x10 asks the body overlay's slot 0 (`SetBodyOverlayWeightSlot0`) and skips the
    /// WieldModelOverlay tree though it is named; the WieldModel tree is still applied before it.
    #[test]
    fn apply_wield_model_trees_bit_0x10_asks_the_overlay_not_its_tree_0x006b79bb() {
        for slots in [0x10, 0x13, 0x1F] {
            let applied = apply_wield_model_trees(true, &item_wield("W.anb", "WO.anb", slots));
            assert_eq!(applied.trees, ["W.anb"]);
            assert!(applied.ask_body_overlay);
        }
        let applied = apply_wield_model_trees(true, &item_wield("", "", 0x10));
        assert!(applied.trees.is_empty() && applied.ask_body_overlay);
    }

    /// 0x006B79C2: the ask's blend is the float at 0x00B0F26C, 0.05, and it is what the overlay's asks take a wield ask at.
    #[test]
    fn apply_wield_model_trees_asks_the_overlay_at_its_blend_0x006b79c2() {
        use crate::animation::body_overlay::{OverlayAsks, Step};
        assert_eq!(WIELD_BODY_OVERLAY_BLEND, 0.05);
        let mut asks = OverlayAsks::default();
        assert_eq!(
            asks.ask(0.2, 0.0, false, true),
            Step::Make {
                weight: 0.2,
                blend: WIELD_BODY_OVERLAY_BLEND
            }
        );
    }

    /// 0x006B79D5: without bit 0x10, the WieldModelOverlay tree follows the WieldModel tree where named, and no overlay is asked.
    #[test]
    fn apply_wield_model_trees_without_bit_0x10_applies_the_overlay_tree_0x006b79d5() {
        for slots in [0, 1, 3, 0x0F, 0x20] {
            let applied = apply_wield_model_trees(true, &item_wield("W.anb", "WO.anb", slots));
            assert_eq!(applied.trees, ["W.anb", "WO.anb"]);
            assert!(!applied.ask_body_overlay);
        }
        let d = data();
        let staff = apply_wield_model_trees(true, &WieldModel::of(&d, STAFF));
        assert_eq!(staff.trees, ["Staff.anb", "StaffOverlay.anb"]);
        // A sword names no tree: nothing.
        assert_eq!(
            apply_wield_model_trees(true, &WieldModel::of(&d, SWORD)),
            WieldApplied::default()
        );
    }

    /// 0x006B79AE: EquippableSlots is zeroed before it is read, so an item without the cell reads 0: the overlay tree applies.
    #[test]
    fn apply_wield_model_trees_missing_slots_read_as_zero_0x006b79ae() {
        let mut d = Cells::default();
        d.put(6, 40, "WieldModel", "W.anb");
        d.put(6, 40, "WieldModelOverlay", "WO.anb");
        let item = WieldModel::of(&d, 40);
        assert_eq!(item.equippable_slots, 0);
        let applied = apply_wield_model_trees(true, &item);
        assert_eq!(applied.trees, ["W.anb", "WO.anb"]);
        assert!(!applied.ask_body_overlay);
    }

    /// 0x006B7950 and 0x006B79DA with the kind: applied at an equip (kind 0) and taken out at an unequip (kind 2), so the wielded
    /// item's trees are in the list while it is held and not after.
    #[test]
    fn apply_wield_model_trees_apply_and_remove_0x006b7959() {
        let d = data();
        let a = AppearanceTrees::of(&d, HUMAN);
        let staff = WieldModel::of(&d, STAFF);
        let mut set = TreeSet::for_appearance(&a, false, &none);
        for tree in apply_wield_model_trees(true, &staff).trees {
            set.apply(APPLY, &tree, None);
        }
        assert!(names(&set).ends_with(&["Staff", "StaffOverlay"]));
        for tree in apply_wield_model_trees(true, &staff).trees {
            set.apply(REMOVE, &tree, None);
        }
        assert!(!names(&set).contains(&"Staff") && !names(&set).contains(&"StaffOverlay"));
    }

    /// 0x006B8D7B: a creature that is no humanoid moves no tree, whatever the records.
    #[test]
    fn refresh_weapon_style_trees_not_a_humanoid_moves_nothing_0x006b8d7b() {
        for (stored, chosen) in [(0, 3), (-1, 1), (2, -1), (1, 1)] {
            assert!(refresh_weapon_style_trees(false, stored, chosen).is_empty());
        }
    }

    /// 0x006B8D7B at an equip: the record and style a creature that is no humanoid holds stay, and no tree is moved.
    #[test]
    fn refresh_weapon_style_trees_not_a_humanoid_keeps_its_record_0x006b8d7b() {
        let d = d_with_swords(data());
        let mut w = World::default();
        let (c, sword) = wearer(&mut w, LONGSWORD, 99);
        w.get_mut(c)
            .unwrap()
            .state
            .insert(crate::world::creature::WEAPON_RECORD, 2);
        w.get_mut(c)
            .unwrap()
            .state
            .insert(crate::world::creature::WEAPON_STYLE, 3);
        assert!(equip(&mut w, &d, c, sword, 0));
        let o = w.get(c).unwrap();
        assert_eq!(o.state.get(crate::world::creature::WEAPON_RECORD), Some(&2));
        assert_eq!(crate::world::creature::weapon_style(o), 3);
        assert!(
            !o.creature
                .tree_orders
                .iter()
                .any(|t| matches!(t, TreeOrder::Apply { .. }))
        );
    }

    /// 0x006B8DC0: the chosen record being the stored one moves no tree.
    #[test]
    fn refresh_weapon_style_trees_same_record_moves_nothing_0x006b8dc0() {
        for record in -1..=3 {
            assert!(refresh_weapon_style_trees(true, record, record).is_empty());
        }
    }

    /// 0x006B8DD9 (`SetWeaponSetRecord` 0x007C3600): a changed record is stored with its style, OW 1 and TW 3.
    #[test]
    fn refresh_weapon_style_trees_stores_the_chosen_record_and_style_0x006b8dd9() {
        let d = d_with_swords(data());
        for (base, record, style) in [(LONGSWORD, 0, 1), (GREATSWORD, 2, 3)] {
            let mut w = World::default();
            let (c, item) = wearer(&mut w, base, HUMAN);
            assert!(equip(&mut w, &d, c, item, 0));
            let o = w.get(c).unwrap();
            assert_eq!(o.state.get(crate::world::creature::WEAPON_RECORD), Some(&record));
            assert_eq!(crate::world::creature::weapon_style(o), style);
        }
    }

    /// 0x006B8DE9, 0x006B8DF9, 0x006B8E09, 0x006B8E19: the stored record's tree and overlay removed (kind 2), then the chosen
    /// record's tree and overlay applied (kind 0), in that order.
    #[test]
    fn refresh_weapon_style_trees_removes_old_then_applies_new_0x006b8de9() {
        let (old, new) = (weapon_set_trees(0), weapon_set_trees(3));
        assert_eq!(
            refresh_weapon_style_trees(true, 0, 3),
            [(REMOVE, old.0), (REMOVE, old.1), (APPLY, new.0), (APPLY, new.1)]
        );
        let (old, new) = (weapon_set_trees(2), weapon_set_trees(1));
        assert_eq!(
            refresh_weapon_style_trees(true, 2, 1),
            [(REMOVE, old.0), (REMOVE, old.1), (APPLY, new.0), (APPLY, new.1)]
        );
    }

    /// 0x006B5B3E: the none record's empty names move nothing, so to or from it only the other record's trees move.
    #[test]
    fn refresh_weapon_style_trees_the_none_record_moves_nothing_0x006b5b3e() {
        let ws = weapon_set_trees(1);
        assert_eq!(refresh_weapon_style_trees(true, -1, 1), [(APPLY, ws.0), (APPLY, ws.1)]);
        let tw = weapon_set_trees(2);
        assert_eq!(
            refresh_weapon_style_trees(true, 2, -1),
            [(REMOVE, tw.0), (REMOVE, tw.1)]
        );
    }

    /// The bitm_base rows the weapon-style tests equip: a one-handed sword with a WieldModel and a two-handed one.
    fn d_with_swords(mut d: Cells) -> Cells {
        d.put(6, LONGSWORD, "Type", "2");
        d.put(6, LONGSWORD, "EquippableSlots", "3");
        d.put(6, LONGSWORD, "WieldModel", "Sword.anb");
        d.put(6, GREATSWORD, "Type", "2");
        d.put(6, GREATSWORD, "EquippableSlots", "1");
        d
    }

    const LONGSWORD: i32 = 31;

    const GREATSWORD: i32 = 32;

    /// 0x006C1808 then 0x006C1812: at an equip the style's trees move before the item's wield trees, from the record stored before
    /// the equip: a first sword applies OW, a second in the off hand removes OW and applies DW.
    #[test]
    fn on_item_equipped_moves_the_style_trees_first_0x006c1808() {
        let d = d_with_swords(data());
        let mut w = World::default();
        let (c, first) = wearer(&mut w, LONGSWORD, HUMAN);
        let module = w.module();
        let second = w.add(ObjectType::Item, "j", "j", module, Vec3::ZERO);
        let mut item = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
            base_item: LONGSWORD,
            stack: 1,
            ..Default::default()
        });
        item.owner = c;
        w.get_mut(second).unwrap().item = Some(item);
        let orders = |w: &mut World| std::mem::take(&mut w.get_mut(c).unwrap().creature.tree_orders);
        let apply = |kind, name: &str| TreeOrder::Apply {
            kind,
            name: name.into(),
        };
        let (ow, dw) = (weapon_set_trees(0), weapon_set_trees(3));
        assert!(equip(&mut w, &d, c, first, 0));
        assert_eq!(
            orders(&mut w)[..3],
            [apply(APPLY, ow.0), apply(APPLY, ow.1), apply(APPLY, "Sword.anb")]
        );
        assert!(equip(&mut w, &d, c, second, 1));
        assert_eq!(
            orders(&mut w)[..5],
            [
                apply(REMOVE, ow.0),
                apply(REMOVE, ow.1),
                apply(APPLY, dw.0),
                apply(APPLY, dw.1),
                apply(APPLY, "Sword.anb")
            ]
        );
        assert_eq!(
            w.get(c).unwrap().state.get(crate::world::creature::WEAPON_RECORD),
            Some(&3)
        );
    }

    /// 0x006B8F09, 0x006B8F5E: the main hand item's bitm_base WieldModel first, then its WieldModelOverlay.
    #[test]
    fn add_weapon_animation_trees_0x006b8e70_the_item_s_wield_model_then_its_overlay() {
        let mut d = Cells::default();
        d.put(6, 5, "WieldModelOverlay", "b_overlay.anb");
        d.put(6, 5, "WieldModel", "a_tree.anb");
        let item = WieldModel::of(&d, 5);
        assert_eq!(
            add_weapon_animation_trees(-1, Some(&item)),
            ["a_tree.anb", "b_overlay.anb"]
        );
    }

    /// 0x006B8F0E, 0x006B8F63: an empty cell is not applied, and the item's other tree still is.
    #[test]
    fn add_weapon_animation_trees_0x006b8e70_an_empty_item_cell_is_skipped() {
        let d = data();
        let chest = WieldModel::of(&d, CHEST);
        assert_eq!(add_weapon_animation_trees(-1, Some(&chest)), ["ArmourOverlay.anb"]);
        let mut d = Cells::default();
        d.put(6, 5, "WieldModel", "a_tree.anb");
        let only_tree = WieldModel::of(&d, 5);
        assert_eq!(add_weapon_animation_trees(-1, Some(&only_tree)), ["a_tree.anb"]);
        let sword = WieldModel::of(&data(), SWORD);
        assert!(add_weapon_animation_trees(-1, Some(&sword)).is_empty());
    }

    /// 0x006B8ECC: with nothing in the main hand the item's trees are skipped, and the record's are still applied.
    #[test]
    fn add_weapon_animation_trees_0x006b8e70_an_empty_hand_still_gives_the_record_s_trees() {
        assert_eq!(add_weapon_animation_trees(1, None), ["WS.anb", "WSOverlay.anb"]);
        assert!(add_weapon_animation_trees(-1, None).is_empty());
    }

    /// 0x006B8FC0, 0x006B8FF9: after the item's trees, the record's tree (+4) and then its overlay tree (+0x20); the none
    /// record's empty names apply to nothing (0x006B5B3E).
    #[test]
    fn add_weapon_animation_trees_0x006b8e70_the_record_s_trees_follow_the_item_s() {
        let staff = WieldModel::of(&data(), STAFF);
        for record in 0..4 {
            let (tree, overlay) = weapon_set_trees(record);
            assert_eq!(
                add_weapon_animation_trees(record, Some(&staff)),
                ["Staff.anb", "StaffOverlay.anb", tree, overlay]
            );
        }
        assert_eq!(
            add_weapon_animation_trees(-1, Some(&staff)),
            ["Staff.anb", "StaffOverlay.anb"]
        );
    }

    /// 0x006B8F22, 0x006B8F77, 0x006B8FC4, 0x006B8FFD: every tree goes to `ApplyAnimationTree` with the caller's kind, so
    /// kind 0 adds them all to the set in order, and kind 2 removes them all.
    #[test]
    fn add_weapon_animation_trees_0x006b8e70_each_tree_is_applied_with_the_caller_s_kind() {
        let staff = WieldModel::of(&data(), STAFF);
        let trees = add_weapon_animation_trees(1, Some(&staff));
        let mut set = TreeSet::default();
        for tree in &trees {
            set.apply(APPLY, tree, None);
        }
        assert_eq!(names(&set), ["Staff", "StaffOverlay", "WS", "WSOverlay"]);
        for tree in &trees {
            set.apply(REMOVE, tree, None);
        }
        assert!(names(&set).is_empty());
    }

    /// 0x006BDC70: `BuildModel` calls this with kind 0, so a built model holds the item's trees in front of the record's.
    #[test]
    fn add_weapon_animation_trees_0x006b8e70_build_model_adds_them() {
        let d = data();
        let a = AppearanceTrees::of(&d, HUMAN);
        let staff = WieldModel::of(&d, STAFF);
        let set = built_trees(&a, false, &none, false, &[], 1, Some(&staff));
        let n = names(&set);
        let at = |t: &str| n.iter().position(|x| *x == t).unwrap();
        assert!(at("Staff") < at("WS"));
        assert!(at("StaffOverlay") < at("WSOverlay"));
    }

    /// 0x007C3567: a two-handed Type 2 main hand is TW, the off hand never read.
    #[test]
    fn choose_weapon_set_record_0x007c3500_a_two_handed_melee_main_is_tw() {
        for off in [
            None,
            Some((3, false)),
            Some((2, false)),
            Some((2, true)),
            Some((9, false)),
        ] {
            assert_eq!(choose_weapon_set_record(Some((2, true)), off), 2, "{off:?}");
        }
    }

    /// 0x007C35DE: a one-handed Type 2 main hand with nothing in the off hand is OW.
    #[test]
    fn choose_weapon_set_record_0x007c3500_one_hand_and_an_empty_off_hand_is_ow() {
        assert_eq!(choose_weapon_set_record(Some((2, false)), None), 0);
    }

    /// 0x007C35B3: a one-handed Type 2 main hand with a Type 3 off hand (a shield) is WS.
    #[test]
    fn choose_weapon_set_record_0x007c3500_a_shield_in_the_off_hand_is_ws() {
        assert_eq!(choose_weapon_set_record(Some((2, false)), Some((3, false))), 1);
        assert_eq!(choose_weapon_set_record(Some((2, false)), Some((3, true))), 1);
    }

    /// 0x007C35CB: a one-handed Type 2 main hand with a Type 2 off hand is DW, the off hand's two-handedness not asked.
    #[test]
    fn choose_weapon_set_record_0x007c3500_a_melee_off_hand_is_dw() {
        assert_eq!(choose_weapon_set_record(Some((2, false)), Some((2, false))), 3);
        assert_eq!(choose_weapon_set_record(Some((2, false)), Some((2, true))), 3);
    }

    /// 0x007C35C9: any other off hand Type next to a one-handed melee main hand leaves the none record.
    #[test]
    fn choose_weapon_set_record_0x007c3500_another_off_hand_is_none() {
        for t in [0, 1, 4, 5, 6, 7] {
            assert_eq!(choose_weapon_set_record(Some((2, false)), Some((t, false))), -1, "{t}");
        }
    }

    /// 0x007C3544, 0x007C3554: an empty main hand, or one whose Type is not 2, is the none record whatever the off hand.
    #[test]
    fn choose_weapon_set_record_0x007c3500_no_melee_main_hand_is_none() {
        for off in [None, Some((3, false)), Some((2, false))] {
            assert_eq!(choose_weapon_set_record(None, off), -1, "{off:?}");
            for t in [0, 3, 5, 6] {
                assert_eq!(choose_weapon_set_record(Some((t, true)), off), -1, "{t} {off:?}");
                assert_eq!(choose_weapon_set_record(Some((t, false)), off), -1, "{t} {off:?}");
            }
        }
    }

    /// The record's +4 and +0x20 (the copies at 0x007C3519 to 0x007C3584 and `StringPairEntry::operator=` 0x0069F7E0): each
    /// choice carries its record's tree and overlay tree, the none record's two empty names.
    #[test]
    fn choose_weapon_set_record_0x007c3500_each_record_names_its_trees() {
        let trees = |main, off| weapon_set_trees(choose_weapon_set_record(main, off));
        assert_eq!(trees(Some((2, true)), None), ("TW.anb", "TWOverlay.anb"));
        assert_eq!(trees(Some((2, false)), None), ("OW.anb", "OWOverlay.anb"));
        assert_eq!(trees(Some((2, false)), Some((3, false))), ("WS.anb", "WSOverlay.anb"));
        assert_eq!(trees(Some((2, false)), Some((2, false))), ("DW.anb", "DWOverlay.anb"));
        assert_eq!(trees(None, None), ("", ""));
    }

    /// An EquipItem script command (392) run over the cells: what it leaves in the wearer's queue of tree orders.
    fn equip(w: &mut World, d: &Cells, creature: u32, item: u32, slot: i32) -> bool {
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
            value::Value,
        };
        use std::sync::Arc;
        let args = [
            Value::Object(creature),
            Value::Object(item),
            Value::Int(slot),
            Value::Int(-1),
        ];
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: EQUIP_ITEM,
            args: 4,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = creature;
        let mut f = Functions::new(w);
        f.data = Some(d);
        machine.run(&script, &mut f).unwrap();
        machine.stack().last() == Some(&Value::Int(1))
    }

    fn wearer(w: &mut World, base_item: i32, appearance: i32) -> (u32, u32) {
        use crate::game::items::{ItemData, ItemTemplate};
        let module = w.module();
        let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        w.get_mut(c).unwrap().appearance = appearance;
        let item = w.add(ObjectType::Item, "i", "i", module, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            base_item,
            stack: 1,
            ..Default::default()
        });
        data.owner = c;
        w.get_mut(item).unwrap().item = Some(data);
        (c, item)
    }

    /// 0x006C16E0 (`OnItemEquipped`: 0x006C1808 `RefreshWeaponStyleTrees`, 0x006C1812 `ApplyWieldModelTrees(item, 0)`, 0x006C1850
    /// `RefreshWieldedWeapons`): a staff put in the main hand of a humanoid asks its WieldModel and overlay trees applied (kind 0),
    /// then the refresh sheathes (the trees' move of `UpdateWeaponTrees(0, 0)`); the same item taken off asks them removed (kind 2).
    #[test]
    fn on_item_equipped_applies_the_wield_trees_0x006c1812() {
        let mut d = data();
        d.put(6, STAFF, "Type", "5");
        let mut w = World::default();
        let (c, staff) = wearer(&mut w, STAFF, HUMAN);
        let orders = |w: &mut World| std::mem::take(&mut w.get_mut(c).unwrap().creature.tree_orders);
        assert!(equip(&mut w, &d, c, staff, 0));
        let apply = |kind, name: &str| TreeOrder::Apply {
            kind,
            name: name.into(),
        };
        assert_eq!(
            orders(&mut w),
            [
                apply(0, "Staff.anb"),
                apply(0, "StaffOverlay.anb"),
                TreeOrder::WeaponTrees { equip: false }
            ]
        );
        // Taken off (UnequipItem, 393): `OnItemUnequipped` 0x006C1A95 asks them removed.
        use crate::scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
            value::Value,
        };
        let ops = vec![
            Op::Const(Value::Object(staff)),
            Op::Const(Value::Object(c)),
            Op::Action {
                command: UNEQUIP_ITEM,
                args: 2,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        let mut f = Functions::new(&mut w);
        f.data = Some(&d);
        machine.run(&script, &mut f).unwrap();
        assert_eq!(
            orders(&mut w),
            [
                apply(2, "Staff.anb"),
                apply(2, "StaffOverlay.anb"),
                TreeOrder::WeaponTrees { equip: false }
            ]
        );
    }

    /// 0x006B79C0 at an equip: an item with EquippableSlots bit 0x10 asks the body overlay's slot 0 and applies no overlay tree; a
    /// creature that is not a humanoid (0x006B790E) asks and applies nothing.
    #[test]
    fn on_item_equipped_asks_the_body_overlay_for_bit_0x10_0x006b79c0() {
        let d = data();
        let mut w = World::default();
        let (c, chest) = wearer(&mut w, CHEST, HUMAN);
        assert!(equip(&mut w, &d, c, chest, 4));
        let o = w.get(c).unwrap();
        assert!(o.creature.wield_overlay_ask);
        assert!(
            !o.creature
                .tree_orders
                .iter()
                .any(|t| matches!(t, TreeOrder::Apply { name, .. } if name == "ArmourOverlay.anb"))
        );
        // A creature whose appearance row is no humanoid's (no combat_humanoid tree there).
        let mut w = World::default();
        let (c, chest) = wearer(&mut w, CHEST, 99);
        assert!(equip(&mut w, &d, c, chest, 4));
        let o = w.get(c).unwrap();
        assert!(!o.creature.wield_overlay_ask);
        assert!(
            !o.creature
                .tree_orders
                .iter()
                .any(|t| matches!(t, TreeOrder::Apply { .. }))
        );
    }

    /// #444, 0x006AAC00 (`OnEquipAnimationEvent`: events 3 to 6 alone reach `HandleEquipAnimationEvent`): a staff's draw (row 108,
    /// EquipR at 0.2 s, BlendStart 11 at 0.23 s) leaves the main hand drawn; the clip's other events move no hand and no tree.
    #[test]
    fn only_the_equip_events_move_the_hands_0x006aac00() {
        let mut w = World::default();
        let module = w.module();
        let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        crate::world::creature::equip_animation_event(w.get_mut(c).unwrap(), 3);
        let orders = w.get(c).unwrap().creature.tree_orders.clone();
        for id in [0, 1, 2, 7, 11, 13] {
            crate::world::creature::equip_animation_event(w.get_mut(c).unwrap(), id);
        }
        assert!(crate::world::creature::hand_drawn(w.get(c).unwrap(), true));
        assert_eq!(w.get(c).unwrap().creature.tree_orders, orders);
    }

    /// 0x006AAC04, 0x006AAC07: each of 3 EquipR, 4 EquipL, 5 UnequipR, 6 UnequipL moves its own hand, drawn at an Equip and
    /// sheathed at an Unequip, and asks one move of the trees (a draw for 3 and 4, a sheathe for 5 and 6).
    #[test]
    fn on_equip_animation_event_0x006aac00_moves_the_events_hand() {
        for (id, main, drawn) in [(3, true, true), (4, false, true), (5, true, false), (6, false, false)] {
            let (mut w, c) = armed(1, !drawn, !drawn);
            crate::world::creature::equip_animation_event(w.get_mut(c).unwrap(), id);
            let o = w.get(c).unwrap();
            assert_eq!(
                crate::world::creature::hand_drawn(o, main),
                drawn,
                "event {id}: its hand"
            );
            assert_eq!(
                crate::world::creature::hand_drawn(o, !main),
                !drawn,
                "event {id}: the other hand untouched"
            );
            assert_eq!(o.creature.tree_orders, [TreeOrder::WeaponTrees { equip: drawn }]);
        }
    }

    /// Each event alone, in the clip's order: a sword and shield's draw (EquipL, EquipR) leaves both hands drawn, its sheathe
    /// (UnequipR, UnequipL) both sheathed, one move of the trees per event.
    #[test]
    fn on_equip_animation_event_0x006aac00_each_event_in_order() {
        let (mut w, c) = armed(1, false, false);
        crate::world::creature::equip_animation_event(w.get_mut(c).unwrap(), 4);
        assert!(
            !crate::world::creature::weapons_drawn(w.get(c).unwrap()),
            "WS asks for both hands"
        );
        crate::world::creature::equip_animation_event(w.get_mut(c).unwrap(), 3);
        assert!(crate::world::creature::weapons_drawn(w.get(c).unwrap()));
        crate::world::creature::equip_animation_event(w.get_mut(c).unwrap(), 5);
        let o = w.get(c).unwrap();
        assert!(!crate::world::creature::hand_drawn(o, true) && crate::world::creature::hand_drawn(o, false));
        crate::world::creature::equip_animation_event(w.get_mut(c).unwrap(), 6);
        let o = w.get(c).unwrap();
        assert!(!crate::world::creature::hand_drawn(o, true) && !crate::world::creature::hand_drawn(o, false));
        assert_eq!(
            o.creature.tree_orders,
            [
                TreeOrder::WeaponTrees { equip: true },
                TreeOrder::WeaponTrees { equip: true },
                TreeOrder::WeaponTrees { equip: false },
                TreeOrder::WeaponTrees { equip: false }
            ]
        );
    }

    /// A mode's blend tree as `Engine_SetModalAbilityGUI` (0x0071DA90) queues it: a PlayAnimation command (`QueuePlayAnimation`
    /// 0x0073D150) of row 0x88 or 0x89 at the front of the queue, static, whose tree change `PlayAnimationStart` (0x00744870) makes
    /// sub-action 5 (0x007A2110): the kind is 2 for the off change (0x0071DC07) and `quiet == 0` for the on change (0x0071DC78), so a
    /// script's switch-on puts the tree first (1, carried out as the command starts: sub-action 5 linked at the front) and a save
    /// load's (quiet) last (0, likewise), and the off comes off when the animation is done (linked at the back).
    #[test]
    fn set_modal_ability_gui_0x0071da90_queues_a_play_animation_that_carries_the_tree_kind() {
        use crate::game::performing::animation_tree_order;
        const ABILITIES: i32 = 1;
        const MODE: i32 = 17010;
        let mut cells = Cells::default();
        cells.put(ABILITIES, MODE, "BlendTree", "mode");
        let mut w = World::default();
        let module = w.module();
        let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        let mut f = crate::scripting::functions::Functions::new(&mut w);
        f.data = Some(&cells);
        f.set_modal_ability(c, MODE, true, false);
        f.set_modal_ability(c, MODE, false, false);
        f.set_modal_ability(c, MODE, true, true);
        let queued: Vec<_> = w.get(c).unwrap().commands.iter().cloned().collect();
        assert!(
            queued
                .iter()
                .all(|command| command.is_static && command.kind == crate::game::commands::PLAY_ANIMATION)
        );
        let order = |at: usize| animation_tree_order(&queued[at]).unwrap();
        // Each is put at the front, so the last asked is the first of the queue.
        let tree = |kind| TreeOrder::Apply {
            kind,
            name: "mode".into(),
        };
        assert_eq!(order(2), (tree(APPLY_FIRST), true));
        assert_eq!(order(0), (tree(APPLY), true));
        assert_eq!(order(1), (tree(REMOVE), false));
        assert_eq!(
            [queued[0].ints[0], queued[1].ints[0], queued[2].ints[0]],
            [0x88, 0x89, 0x88]
        );
    }

    /// AnimBase::AddTree 0x00A61B10: the name is cut of its `.anb`, `.cub` or `.dlb` (0x00A61B98 on), then `StringList::Contains` 0x004C5B30
    /// (`std::find` with `operator==`, 0x004C53C0) asks for it with case: the same name in another case is added again.
    #[test]
    fn anim_base_add_tree_0x00a61b10_cuts_the_extension_and_compares_with_case() {
        let mut set = TreeSet::default();
        set.apply(APPLY, "Stance.dlb", None);
        set.apply(APPLY, "Stance.ANB", None);
        assert_eq!(names(&set), ["Stance"]);
        set.apply(APPLY, "stance", None);
        assert_eq!(names(&set), ["Stance", "stance"]);
    }
}
