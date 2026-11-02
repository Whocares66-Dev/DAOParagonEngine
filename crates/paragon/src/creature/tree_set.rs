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
