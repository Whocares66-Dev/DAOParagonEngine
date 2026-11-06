//! A creature's animation trees, in the order the animation set searches them, and the tree-name facade over them
//! (#368, from the readings of `AnimBase` and `GraphicsStructures::Object`; DAOLib dev/ANIMATION.md).
//!
//! - **The order is the priority.** `AnimBase` keeps its trees' names in a list (+0x64) and finds a node (`GetNodeById`,
//!   0x00A5E3F0, and `HasAnimation`'s test, 0x00A5E390) in the first tree, from index 0, that has it. `MoveTree`
//!   (0x00A60810) takes a name (its `.anb` cut off) and a position: 0 puts it first, `0x7FFFFFFF` last (the combat set's
//!   mark: lowest, not highest), any other the index; a name the list lacks, or one already where it is asked to be, does
//!   nothing (0x00A608D4, 0x00A608E9, 0x00A60907, 0x00A60923).
//! - **The facade** (`Object` slots 9 to 32, 0x00546EB0 to 0x00547FC0) takes a tree name and a node name. A tree name is
//!   found without case. An empty one asks each tree in order and takes the first that says yes, for `HasNode`, the `Is*`
//!   queries and `GetClipLength` ([`TreeSet::ask`]); the setters and the getters need a named tree, and answer false,
//!   time 0.0, weight 0.0, flags 0 or length -1.0 without one (0x00546F93, 0x005471FE, 0x00547210): no setter or getter
//!   is ported, for none of the per-node weights, speeds and seeks is Paragon's (Bevy's graph holds them; #385).

/// What `ApplyAnimationTree` (`CCCreature`, 0x006B5B30) does with a tree name and its kind (`ApplyAnimationTree`'s fields: kind 0 adds the
/// tree, kind 1 adds it and puts it first, kind 2 removes it; any other kind does nothing but the look-at clips' restart).
/// An empty name does nothing at all (0x006B5B3E: the name's length at +0x14 is tested first).
///
/// - Kinds 0 and 1 call the animation set's slot 0x8C, `AnimBase::AddTree` (0x00A61B10, `(name, 0xF)`: the name's `.anb`, `.cub` or
///   `.dlb` cut off, pushed last unless the list already has it), and kind 1 then `MoveTreeToPosition(name, 0)` (0x00A60810).
/// - Kind 2 reads the playing animation's root tree before the tree is gone (`GetClipRootTreeName` 0x00A5F440 over
///   `FindTreeNameForClip` 0x00A5E730: the first tree of the list that has the clip), calls slot 0x94, `AnimBase::RemoveTree`
///   (0x00A62030), and if the playing clip's tree was the one removed, plays it again with `CCCreature::Play` (slot 0xB0, 0x006AA7E0)
///   at speed 1.0 and blend -2.0 (0x00AFF63C), the same animation if it loops, else animation 1, the pause.
pub const APPLY: i32 = 0;
pub const APPLY_FIRST: i32 = 1;
pub const REMOVE: i32 = 2;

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

/// A name without the `.anb` that may end it.
fn bare(name: &str) -> &str {
    match name.len().checked_sub(4) {
        Some(at) if name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(".anb") => &name[..at],
        _ => name,
    }
}

/// The trees of an animation set, by name, the first searched first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeSet {
    names: Vec<String>,
}

impl TreeSet {
    /// A tree added after the others, as the set is built, its name as given.
    pub fn add(&mut self, name: &str) {
        self.names.push(name.to_owned());
    }

    /// `ApplyAnimationTree`'s effect on the set (see [`APPLY`]), and the row it plays again, if any, for the caller to play with a
    /// blend of -2.0 at speed 1.0. A tree the set already has is not added twice (`AnimBase::AddTree` tests the list, 0x00A61B7F).
    /// INFERRED: the name compared without case, as `index_of` does; the exe's `StringList::Contains` was not read for it.
    pub fn apply(&mut self, kind: i32, name: &str, playing: Option<Playing<'_>>) -> Replay {
        if name.is_empty() {
            return None;
        }
        match kind {
            APPLY | APPLY_FIRST => {
                if self.index_of(name).is_none() {
                    self.names.push(bare(name).to_owned());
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
                }
                let playing = playing?;
                root.filter(|r| r.eq_ignore_ascii_case(bare(name)))
                    .map(|_| if playing.loops { playing.row } else { 1 })
            }
            _ => None,
        }
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.iter().map(String::as_str)
    }

    fn index_of(&self, name: &str) -> Option<usize> {
        let name = bare(name);
        self.names.iter().position(|n| bare(n).eq_ignore_ascii_case(name))
    }

    /// `MoveTree` (0x00A60810): the tree to position `to` (0 first, [`LAST`] last, else that index).
    pub fn move_tree(&mut self, name: &str, to: i32) {
        let Some(from) = self.index_of(name) else { return };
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

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn moving_a_tree_first_or_last_or_to_an_index() {
        let mut s = set(&["a.anb", "b", "c", "d"]);
        s.move_tree("C.ANB", 0);
        assert_eq!(order(&s), ["c", "a.anb", "b", "d"]);
        s.move_tree("c", LAST);
        assert_eq!(order(&s), ["a.anb", "b", "d", "c"]);
        s.move_tree("a", 2);
        assert_eq!(order(&s), ["b", "d", "a.anb", "c"]);
        // Already there, or not in the set: nothing.
        s.move_tree("c", LAST);
        s.move_tree("b", 0);
        s.move_tree("zz", 0);
        assert_eq!(order(&s), ["b", "d", "a.anb", "c"]);
    }

    fn has_in(trees: &'static [(&'static str, i32)]) -> impl Fn(&str, i32) -> bool {
        move |t, row| trees.contains(&(t, row))
    }

    #[test]
    fn applying_adds_once_at_the_end_and_kind_one_puts_it_first() {
        let mut s = set(&["own"]);
        assert_eq!(s.apply(APPLY, "Stance.anb", None), None);
        assert_eq!(s.apply(APPLY, "stance", None), None);
        assert_eq!(order(&s), ["own", "Stance"], "the .anb cut off, not added twice");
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

    #[test]
    fn the_last_mark_is_the_lowest_priority_and_the_first_hit_wins() {
        // The combat set is marked 0x7FFFFFFF: a node both sets have resolves to the explore one.
        let mut s = set(&["combat", "explore"]);
        s.move_tree("combat", LAST);
        let has = |tree: &str| (tree == "combat" || tree == "explore").then(|| tree.to_owned());
        assert_eq!(s.ask("", has).as_deref(), Some("explore"));
    }

    #[test]
    fn the_facade_asks_all_trees_only_without_a_name() {
        let s = set(&["a", "b"]);
        let only_b = |tree: &str| (tree == "b").then_some(1);
        assert_eq!(s.ask("", only_b), Some(1));
        assert_eq!(s.ask("B", only_b), Some(1));
        assert_eq!(s.ask("a", only_b), None);
    }
}
