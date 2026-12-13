use super::*;

/// 0x00813CD2-0x00813CDE: a node whose plays-once bit is clear loops, one with it set plays once (0x00813CDA); the
/// mask is BL = 1 (0x00813CDC), so only bit 0 is read; FindNode's -1 (no node) returns false with `looping`
/// unwritten, no answer (0x00813CBA).
#[test]
fn is_looping_0x00813ca0_reads_the_plays_once_bit_alone() {
    for (flags, looping) in [
        (0, true),
        (NODE_PLAYS_ONCE, false),
        (0xFE, true),
        (0x2, true),
        (0xFF, false),
    ] {
        assert_eq!(is_looping(Some(flags)), Some(looping), "{flags:#x}");
    }
    assert_eq!(is_looping(Some(0x100 | NODE_PLAYS_ONCE)), Some(false));
    assert_eq!(is_looping(None), None);
}

/// A set of the trees named, in that order.
pub(super) fn set(names: &[&str]) -> TreeSet {
    let mut set = TreeSet::default();
    for n in names {
        set.add(n);
    }
    set
}

/// The names of a set, in order.
pub(super) fn order(set: &TreeSet) -> Vec<&str> {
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

/// 0x00A608FD to 0x00A6091A: the 0x7FFFFFFF mark puts the tree last, the others in their order; one already last
/// stays.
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

/// 0x00A608E9 to 0x00A60936: any other position takes the tree out and inserts it at that index; one already there
/// stays.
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

#[test]
fn move_tree_detaches_shared_names_only_when_the_destination_requires_a_move() {
    let original = set(&["a", "b", "c"]);
    let mut copy = original.clone();
    let shared = |s: &TreeSet| std::ptr::eq(s.names().next().unwrap(), original.names().next().unwrap());
    copy.move_tree("b", -1);
    copy.move_tree("c", LAST);
    assert!(shared(&copy));
    assert_eq!(copy, original);

    // An explicit oversized position is clamped only after removal, even for the last tree.
    copy.move_tree("c", 99);
    assert!(!shared(&copy));
    assert_eq!(copy, original);

    let mut copy = original.clone();
    copy.move_tree("b", 99);
    assert_eq!(copy, set(&["a", "c", "b"]));
    assert_eq!(original, set(&["a", "b", "c"]));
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

/// `ApplyAnimationTree` kind 1 (0x006B5CB4): `AddTree` cuts the extension of any case and the move finds the cut
/// name.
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

/// `ApplyAnimationTree` (0x006B5B30) at 0x006B5B6F: an empty name does nothing for any kind, a removal's replay
/// included.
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

/// 0x006B5BB2: the root is read before the removal, the first tree that has the clip; only that tree's removal
/// replays.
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

/// 0x006B5C05 cuts the .anb off without case; 0x006B5C38 (`std::operator==` 0x004C0DE0) compares with the root with
/// case.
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

/// 0x006B5BB9, 0x006B5C38: the replay compares names only, whether or not the set held the tree. With no tree
/// holding the clip the root stays empty, which a name of only ".anb" matches.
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

/// 0x006B5CCF to 0x006B5CD8: every kind joins at `GetLookAt` and `LookAt::StartPartClips` (0x006C9EF0), a kind that
/// is none of the three too (0x006B5B8D jumps there), so the restart hangs on the name alone; an empty one skips it
/// (0x006B5B6F).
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

/// 0x00694E81 and 0x00694E88: with a base, a row is had exactly when some tree holds its node, whichever tree that
/// is.
#[test]
fn has_animation_0x00694e70_a_node_in_any_tree() {
    let s = set(&["own", "combat"]);
    assert!(has_animation(&s, 5));
    assert!(has_animation(&s, 7), "only the second tree has it");
    assert!(!has_animation(&s, 8), "no tree has it");
    let first = s.ask("", |tree| NODES.contains(&(tree, 5)).then(|| tree.to_owned()));
    assert_eq!(first.as_deref(), Some("own"), "the search runs from index 0");
}

/// 0x00694E81: the row is passed on unchanged; a row the trees lack is not had, even where its Replacement is
/// (following it is `CCObject::Play`'s, 0x0069B3D0).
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

/// 0x00A5E52B, 0x00A5E533: row 0 answers none before the lock, and no tree is asked, even one holding a node of
/// id 0.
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

/// `ModelAnimationTree::GetClipLength`'s (0x00813E60) answer for a node its tree lacks, in seconds: the -1.0 that
/// `GetNodeLengthByName` (0x00A5EE50) turns into `MISSING_NODE_MS`.
const MISSING: f32 = crate::game::cast::MISSING_NODE_MS as f32 / 1000.0;

/// `Object::GetClipLength` (0x00547210) over `s`: `ask`, each tree answering its length for `node` from `clips`
/// (tree, node, seconds), and -1.0 where no tree answers. Records the trees asked, in order. `StopAnimationNode`
/// finds its tree the same way (`FindAnimationTree` 0x005485E0: none reaches no tree, 0x00546EBE; the one found
/// alone is asked, 0x00546ED6).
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

/// 0x00813E82: `FindNode` answers -1, and the -1.0 of 0x00AE2E00 stored at 0x00813E61 is returned untouched;
/// 0x00813EB1..0x00813EB6: a found entry's answer (`Entry::GetClipLength` 0x00811CE0) is the answer, unchanged: a
/// length, zero, and the entry's own -1.0 where it holds no clip.
#[test]
fn model_animation_tree_get_clip_length_0x00813e60_answers_the_entrys_length_or_minus_one() {
    assert_eq!(model_animation_tree_get_clip_length(None), -1.0);
    assert_eq!(model_animation_tree_get_clip_length(None), NO_CLIP_LENGTH);
    for length in [2.267, 0.0, -1.0] {
        assert_eq!(model_animation_tree_get_clip_length(Some(length)), length);
    }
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

/// 0x00A5EE86, 0x00A5EEC0: no tree has the clip, the empty name asks every tree, none answers, and the -1.0 s
/// (`NO_CLIP_LENGTH`) is -1000 ms (`MISSING_NODE_MS`).
#[test]
fn get_node_length_by_name_0x00a5ee50_no_tree_with_the_clip_is_missing_node_ms() {
    let s = set(&["a", "b"]);
    let asked = std::cell::RefCell::new(Vec::new());
    let answer = s.ask("", |t| {
        asked.borrow_mut().push(t.to_owned());
        None::<f32>
    });
    assert_eq!(*asked.borrow(), ["a", "b"]);
    let seconds = model_animation_tree_get_clip_length(answer);
    assert_eq!(seconds, NO_CLIP_LENGTH);
    assert_eq!((f64::from(seconds) * 1000.0) as i32, crate::game::cast::MISSING_NODE_MS);
    // ReleaseClipAttachments' JLE at 0x00A6043F: -1000 ms stops nothing.
    assert!(
        crate::audio::clip_sounds::release_clip_attachments(
            &mut vec![("walk".into(), 1u32), ("idle".into(), 2), ("walk".into(), 3)],
            "walk",
            seconds
        )
        .is_empty()
    );
}

/// 0x00A5E730, 0x00A5EE97: the length is the first tree's, in the list's order, that has the clip; a later tree
/// with it is not asked.
#[test]
fn get_node_length_by_name_0x00a5ee50_takes_the_first_tree_with_the_clip() {
    let mut s = set(&["a", "b", "c"]);
    let clips = [("b", 2.0f32), ("c", 3.0)];
    let asked = std::cell::RefCell::new(Vec::new());
    let length = |t: &str| {
        asked.borrow_mut().push(t.to_owned());
        clips.iter().find(|c| c.0 == t).map(|c| c.1)
    };
    assert_eq!(s.ask("", length), Some(2.0));
    assert_eq!(*asked.borrow(), ["a", "b"]);
    s.move_tree("c", 0);
    asked.borrow_mut().clear();
    let length = |t: &str| {
        asked.borrow_mut().push(t.to_owned());
        clips.iter().find(|c| c.0 == t).map(|c| c.1)
    };
    assert_eq!(s.ask("", length), Some(3.0));
    assert_eq!(*asked.borrow(), ["c"]);
}
