use super::{APPLY, APPLY_FIRST, REMOVE};

/// The animation playing when a tree is removed: its row, whether it loops (`IsAnimationLooping`), and whether a tree
/// has a node for it (the root tree is the first of the set that has).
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
pub use paragon_formats::anb::PLAYS_ONCE as NODE_PLAYS_ONCE;

/// `Animation::ModelAnimationTree::IsLooping` (0x00813CA0): given the flags of the node `FindNode` (slot 0x70,
/// 0x00813720) found for a clip, or none where the tree has no such node (-1, the JZ at 0x00813CBA), whether the clip
/// loops: its [`NODE_PLAYS_ONCE`] bit clear. `None` for no node: the exe then answers false and leaves its `looping`
/// out-parameter as its caller set it.
pub fn is_looping(node_flags: Option<u32>) -> Option<bool> {
    node_flags.map(paragon_formats::anb::flags_loop)
}

/// The length `Animation::ModelAnimationTree::GetClipLength` (0x00813E60) answers for a node its tree lacks, in
/// seconds: the float at 0x00AE2E00 it stores before it looks (0x00813E61), and returns untouched when `FindNode`
/// answers -1 (the JZ at 0x00813E82). Times 1000 it is [`paragon_math::time::MISSING_NODE_MS`].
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

/// A name without the `.anb` that may end it.
fn bare(name: &str) -> &str {
    without_extension(name, &[".anb"])
}

/// The name `AnimBase::AddTree` (0x00A61B10) keeps: without the four characters of an `.anb`, `.cub` or `.dlb` that
/// ends it (each tested with an ends-with that compares without case, 0x00A61B98 and on; the four erased,
/// `FUN_004C3F90`; the 0x00A61B7F the register named lies inside the `MOV` before the first test). The length of the
/// extension `AddTree` cuts off (`ADD ECX, -0x4` at 0x00A61BB8, the erase of four characters).
const EXTENSION_LEN: usize = 4;

fn added_name(name: &str) -> &str {
    without_extension(name, &[".anb", ".cub", ".dlb"])
}

fn without_extension<'a>(name: &'a str, extensions: &[&str]) -> &'a str {
    let Some((stem, extension)) = name
        .len()
        .checked_sub(EXTENSION_LEN)
        .and_then(|at| name.split_at_checked(at))
    else {
        return name;
    };
    if extensions.iter().any(|e| extension.eq_ignore_ascii_case(e)) {
        stem
    } else {
        name
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TreeEntry {
    name: String,
    /// `TreeRecord::isOverrideTree` (`AnimBase::AddTree` 0x00A61B10, `(flags >> 4) & 1`): skipped by
    /// `AnimBase::FindTreeNameForClip` (0x00A5E730) so a creature's own sync-victim `OverrideTree` is not selected as
    /// a normal clip source on the creature itself.
    is_override_tree: bool,
}

/// The trees of an animation set, by name, the first searched first: the one list a creature's clips are found in (its
/// appearance's trees, its weapon set's and wielded items', its modes' and abilities'), in the order the animation set
/// (`AnimBase` +0x64) holds them and the exe's functions move them. Nothing else keeps that order. The names are shared
/// between copies until one is changed, so a copy (a body's held out of the world for a call) costs no names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeSet {
    entries: std::sync::Arc<Vec<TreeEntry>>,
    /// The list's arrangement as a number (the names, without case, and override flags, in order): what a cache of the
    /// clips the list finds is keyed by, so it can never be of an order the list is no longer in.
    stamp: u64,
}

/// The trees of a body with none: what an object with no animation base's record asks
/// ([`crate::animation::body_animation_loops`]).
pub static NO_TREES: std::sync::LazyLock<TreeSet> = std::sync::LazyLock::new(TreeSet::default);

impl TreeSet {
    /// The arrangement now: equal for equal lists, and changed by any change of the names or their order.
    pub fn stamp(&self) -> u64 {
        self.stamp
    }

    fn restamp(&mut self) {
        // FNV-1a over each name's lower-cased bytes, override flag, and a separator.
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for entry in self.entries.iter() {
            for byte in entry
                .name
                .bytes()
                .map(|b| b.to_ascii_lowercase())
                .chain([u8::from(entry.is_override_tree), 0])
            {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        self.stamp = hash;
    }

    /// The entries to change, this copy's own.
    fn entries_mut(&mut self) -> &mut Vec<TreeEntry> {
        std::sync::Arc::make_mut(&mut self.entries)
    }

    /// A tree added after the others, as the set is built, its name as given.
    pub fn add(&mut self, name: &str) {
        self.entries_mut().push(TreeEntry {
            name: name.to_owned(),
            is_override_tree: false,
        });
        self.restamp();
    }

    /// Registers a tree with `is_override_tree = true` (`AnimBase::AddTree` 0x00A61B10 with bit 4 `0x10` set,
    /// `LoadAppearanceTree` 0x006A1470 for `OverrideTree`) so it stays in the set without shadowing normal animation
    /// lookups (`FindTreeNameForClip` 0x00A5E730 skips `isOverrideTree`).
    pub fn add_override(&mut self, name: &str) {
        if name.is_empty() {
            return;
        }
        let added = added_name(name);
        if let Some(pos) = self.entries.iter().position(|e| e.name == added) {
            if !self.entries[pos].is_override_tree {
                self.entries_mut()[pos].is_override_tree = true;
                self.restamp();
            }
        } else {
            self.entries_mut().push(TreeEntry {
                name: added.to_owned(),
                is_override_tree: true,
            });
            self.restamp();
        }
    }

    /// `ApplyAnimationTree`'s effect on the set (see [`APPLY`]), and the row it plays again, if any, for the caller to
    /// play with a blend of -2.0 at speed 1.0. A tree the set already has is not added twice: `AnimBase::AddTree` asks
    /// `StringList::Contains` (0x004C5B30), a `std::find` over the names with `std::operator==` (0x004C53C0), which
    /// compares with case, the name it was given without its extension ([`added_name`]).
    pub fn apply(&mut self, kind: i32, name: &str, playing: Option<Playing<'_>>) -> Replay {
        if name.is_empty() {
            return None;
        }
        match kind {
            APPLY | APPLY_FIRST => {
                let added = added_name(name);
                if let Some(pos) = self.entries.iter().position(|e| e.name == added) {
                    // `AnimBase::AddTree` (0x00A61B10) always writes `record->isOverrideTree = (flags >> 4) & 1`,
                    // and `ApplyAnimationTree` passes `0x0f` (bit 4 clear).
                    if self.entries[pos].is_override_tree {
                        self.entries_mut()[pos].is_override_tree = false;
                        self.restamp();
                    }
                } else {
                    self.add(added);
                }
                if kind == APPLY_FIRST {
                    self.move_tree(name, 0);
                }
                None
            }
            REMOVE => {
                // GetClipRootTreeName -> FindTreeNameForClip (0x00A5E730) skips `isOverrideTree` entries and compares
                // case-sensitively with the requested name after its `.anb` extension is stripped.
                let replay = playing.and_then(|p| {
                    let root = self.playable_names().find(|t| (p.has)(t, p.row)).unwrap_or_default();
                    (root == bare(name)).then_some(if p.loops { p.row } else { 1 })
                });
                // `AnimBase::RemoveTree` (0x00A62030) strips `.anb`, `.cub`, or `.dlb` and matches case-sensitively.
                let removed = added_name(name);
                if let Some(at) = self.entries.iter().position(|e| e.name == removed) {
                    self.entries_mut().remove(at);
                    self.restamp();
                }
                replay
            }
            _ => None,
        }
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|e| e.name.as_str())
    }

    /// Trees eligible for unnamed clip resolution (`AnimBase::FindTreeNameForClip` 0x00A5E730): every tree in priority
    /// order except `OverrideTree` entries (`flags & 0x10`).
    pub fn playable_names(&self) -> impl Iterator<Item = &str> {
        self.entries
            .iter()
            .filter(|e| !e.is_override_tree)
            .map(|e| e.name.as_str())
    }

    pub fn index_of(&self, name: &str) -> Option<usize> {
        let name = bare(name);
        if name.is_empty() {
            return None;
        }
        self.entries
            .iter()
            .position(|e| bare(&e.name).eq_ignore_ascii_case(name))
    }

    /// `AnimBase::FindTreeIndex` (0x00A5E150): where the tree is in the list, the name asked cut of an `.anb` that ends
    /// it (an ends-with without case) and then found by `Core::VectorIndexOf` (0x0051F550, `std::operator==` 0x004C53C0):
    /// with case, against the names as the list holds them (`AddTree` has cut their extensions).
    fn find_tree_index(&self, name: &str) -> Option<usize> {
        let name = bare(name);
        self.entries.iter().position(|e| e.name == name)
    }

    /// `AnimBase::SwapTreesIfOutOfOrder` (0x00A5E090): where both trees are in the set and `second` is before `first`,
    /// the two change places (each takes the other's slot). Anything else does nothing. The names are found with case
    /// (`IndexOf` 0x0051F550), each without the `.anb` its caller (`SetCombatTrees` 0x006A7F30) cut off:
    /// [`Self::find_tree_index`].
    pub fn swap_trees_if_out_of_order(&mut self, first: &str, second: &str) {
        if let (Some(a), Some(b)) = (self.find_tree_index(first), self.find_tree_index(second))
            && b < a
        {
            self.entries_mut().swap(a, b);
            self.restamp();
        }
    }

    /// `AnimBase::MoveTreeBefore` (0x00A60980): where both trees are in the set and `tree` is behind `before`, `tree`
    /// is taken out and put in `before`'s place, which goes one behind. Anything else does nothing. Each is found as
    /// [`Self::find_tree_index`] finds it.
    pub fn move_tree_before(&mut self, tree: &str, before: &str) {
        if let (Some(from), Some(to)) = (self.find_tree_index(tree), self.find_tree_index(before))
            && to < from
        {
            self.relocate(from, to);
        }
    }

    /// `AnimBase::MoveTreeToPosition` (0x00A60810): the tree to position `to` (0 first, [`LAST`] last, else that
    /// index). An empty name does nothing (its length at +0x14 tested, 0x00A60846). The name asked is cut of an `.anb`
    /// that ends it (an ends-with without case, `FUN_004C0F10` at 0x00A60882, the four erased by `FUN_004C3F90`), then
    /// found in the list by `Core::VectorIndexOf` (0x0051F550, a `std::find` with `operator==`, 0x004C53C0): with case,
    /// against the names as the list holds them (`AddTree` has cut their extensions). A tree already where it is asked
    /// to be stays (0x00A60923, 0x00A60907, 0x00A608E9); another is taken out (`RemoveAt`) and put back at the position
    /// (`InsertAt` 0x00A60936, `push_back` 0x00A6091A for the last mark).
    ///
    /// Not ported: the lock on the set's mutex (+0xF4, 0x00A608B9 to 0x00A60944), for the set is changed through `&mut
    /// self`; and a negative position, which the exe compares as any other index (0x00A608E9) and hands to `InsertAt`.
    /// Every caller passes 0 or the last mark but `LoadAppearanceTree` (0x006A16CC), which passes the index
    /// (`FindTreeIndex`) of the tree it has just replaced, -1 where the set did not hold it: that replacement Paragon
    /// does not make ([`TreeSet::for_appearance`] builds the set anew), so a negative position moves nothing here.
    pub fn move_tree(&mut self, name: &str, to: i32) {
        if name.is_empty() {
            return;
        }
        let Some(from) = self.find_tree_index(name) else {
            return;
        };
        let destination = if to == LAST {
            self.entries.len() - 1
        } else if let Ok(index) = usize::try_from(to) {
            index
        } else {
            return;
        };
        if destination != from {
            self.relocate(from, destination);
        }
    }

    fn relocate(&mut self, from: usize, to: usize) {
        let entries = self.entries_mut();
        let tree = entries.remove(from);
        entries.insert(to.min(entries.len()), tree);
        self.restamp();
    }

    /// `AnimBase::FindNodeByAnimationId` (0x00A5E500): the node the first tree of the list, from index 0, holds for
    /// the animation row, `node` answering for one tree (the tree found by its name in the set's map at +0x38,
    /// 0x00A5E5C7, and its id map at +4 asked for the row, `Core::MapFindValue` 0x005D0AB0 at 0x00A5E620). A tree with
    /// no node for the row passes on to the next (0x00A5E62F); none where no tree has one, and none for row 0, which
    /// asks no tree (0x00A5E533). Every tree of the list is asked, an override tree as any other: the walk tests the
    /// record's id map alone, and `isOverrideTree` is read by `FindTreeNameForClip` (0x00A5E730) only
    /// ([`Self::playable_names`]).
    pub fn find_node_by_animation_id<T>(&self, row: i32, node: impl Fn(&str, i32) -> Option<T>) -> Option<T> {
        if row == 0 {
            return None;
        }
        self.names().find_map(|tree| node(tree, row))
    }

    /// The facade's query: `ask` of the tree named, or, with no name, of each non-override tree in order until one
    /// answers (`AnimBase::FindTreeNameForClip` 0x00A5E730 skips `isOverrideTree`).
    pub fn ask<T>(&self, tree: &str, ask: impl Fn(&str) -> Option<T>) -> Option<T> {
        if tree.is_empty() {
            self.playable_names().find_map(ask)
        } else {
            self.index_of(tree).and_then(|i| ask(&self.entries[i].name))
        }
    }
}
