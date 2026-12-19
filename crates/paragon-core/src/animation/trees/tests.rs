use super::*;

/// 0x00813CD2-0x00813CDE: a node whose plays-once bit is clear loops, one with it set plays once (0x00813CDA); the
/// mask is BL = 1 (0x00813CDC), so only bit 0 is read; FindNode's -1 (no node) returns false with `looping`
/// unwritten, no answer (0x00813CBA).
#[test]
fn is_looping_0x00813ca0_reads_the_plays_once_bit_alone() {
    for (flags, looping) in [(0, true), (1, false), (0xFE, true), (0x2, true), (0xFF, false)] {
        assert_eq!(is_looping(Some(flags)), Some(looping), "{flags:#x}");
    }
    assert_eq!(is_looping(Some(0x101)), Some(false));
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

/// SetBlendTreePriority (0x00A60810) ignores empty and missing names. Only the
/// request loses its .anb suffix. IndexOf (0x0051F550) compares stems with case.
#[test]
fn tree_priority_ignores_empty_missing_and_case_mismatched_names() {
    for (names, name, to) in [
        (&["a", "b", ""][..], "", 0),
        (&["a", "b", "C"], "c", 0),
        (&["a", "b", "C"], "c.anb", 0),
        (&["a", "b", "C"], "A", LAST),
        (&["a", "b.anb"], "b", 0),
        (&["a", "b.anb"], "b.anb", 0),
        (&["a", "b"], "zz", 0),
        (&["a", "b"], "zz", LAST),
        (&["a", "b"], "zz", 1),
    ] {
        let mut s = set(names);
        let stamp = s.stamp();
        s.move_tree(name, to);
        assert_eq!(order(&s), names, "{name:?} to {to}");
        assert_eq!(s.stamp(), stamp);
    }
}

/// SetBlendTreePriority (0x00A60810) through [`TreeSet::move_tree`]: a negative position moves nothing (the exe's one
/// caller passing one, LoadAppearanceTree 0x006A16CC, has no Paragon counterpart: see `move_tree`'s doc) and a tree
/// already last asked to go last stays (0x00A60907). A position past the end puts the tree last: Paragon clamps the
/// index `InsertAt` (0x00A60936) is given (inferred: what `ECDynArray::InsertAt` does past its end is not read). A
/// set copied from another shares its names until a move changes them.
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

/// SetBlendTreePriority (0x00A60810) moves one tree, preserving the others' order.
/// The clip cache keys off stamp(), so a repeated request must preserve that key.
#[test]
fn tree_priority_moves_to_first_last_or_an_index_and_preserves_the_original_set() {
    let original = set(&["a", "b", "c", "d"]);
    for (name, to, expected) in [
        ("c", 0, ["c", "a", "b", "d"]),
        ("b", 0x7fff_ffff, ["a", "c", "d", "b"]),
        ("a", 2, ["b", "c", "a", "d"]),
        ("d", 1, ["a", "d", "b", "c"]),
        ("c.ANB", 1, ["a", "c", "b", "d"]),
    ] {
        let mut copy = original.clone();
        copy.move_tree(name, to);
        assert_eq!(order(&copy), expected);
        assert_eq!(order(&original), ["a", "b", "c", "d"]);
        let stamp = copy.stamp();
        assert_ne!(stamp, original.stamp());
        copy.move_tree(name, to);
        assert_eq!(order(&copy), expected);
        assert_eq!(copy.stamp(), stamp);
    }
    let mut s = original;
    s.move_tree("a", 2);
    s.move_tree("d", 1);
    assert_eq!(order(&s), ["b", "d", "c", "a"]);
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
    s.apply(APPLY_FIRST, "c.ANB", None);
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

/// FindNodeByAnimationId (0x00A5E500) skips row zero and otherwise asks in
/// priority order with the unchanged row, stopping as soon as a tree answers.
#[test]
fn find_node_by_animation_id_asks_only_through_the_first_hit() {
    let trees = &["a", "b", "c"];
    let nodes = [("a", 0), ("b", 0), ("a", 6), ("b", 5), ("c", 5), ("c", 7)];
    for (names, row, found, visits) in [
        (&trees[..2], 0, None, &[][..]),
        (&trees[..], 5, Some("b"), &["a", "b"]),
        (&trees[..], 7, Some("c"), &["a", "b", "c"]),
        (&trees[..2], 9, None, &["a", "b"]),
        (&trees[..2], 0x150, None, &["a", "b"]),
        (&[], 9, None, &[]),
        (&["b", "c"], 5, Some("b"), &["b"]),
    ] {
        let asked = std::cell::RefCell::new(Vec::new());
        let answer = set(names).find_node_by_animation_id(row, |tree, key| {
            assert_eq!(key, row);
            asked.borrow_mut().push(tree.to_owned());
            nodes.contains(&(tree, key)).then(|| tree.to_owned())
        });
        assert_eq!(answer.as_deref(), found, "row {row}");
        assert_eq!(asked.into_inner(), visits, "row {row}");
    }
}

/// Object::GetClipLength (0x00547210) and FindAnimationTree (0x005485E0)
/// ask only a named tree, ignoring case. An empty name asks in list order.
/// Test TreeSet::ask directly so no test double supplies the missing result.
#[test]
fn tree_queries_use_the_requested_tree_or_stop_at_the_first_answer() {
    let clips = [
        ("stance", "idle", 2.0),
        ("combat", "idle", 3.0),
        ("combat", "swing", 1.5),
    ];
    for (name, node, expected, visits) in [
        ("combat", "idle", Some(3.0), &["combat"][..]),
        ("stance", "swing", None, &["stance"]),
        ("CoMbAt", "idle", Some(3.0), &["combat"]),
        ("ambient", "idle", None, &[]),
        ("", "idle", Some(2.0), &["stance"]),
        ("", "swing", Some(1.5), &["stance", "combat"]),
        ("", "missing", None, &["stance", "combat"]),
    ] {
        let asked = std::cell::RefCell::new(Vec::new());
        let answer = set(&["stance", "combat"]).ask(name, |t| {
            asked.borrow_mut().push(t.to_owned());
            clips.iter().find(|c| c.0 == t && c.1 == node).map(|c| c.2)
        });
        assert_eq!(answer, expected, "{name:?} {node}");
        assert_eq!(asked.into_inner(), visits);
    }
    assert_eq!(TreeSet::default().ask("", |_| panic!("no trees")), None::<f32>);
}

/// GetNodeLengthByName (0x00A5EE50) takes the first tree with the clip, including
/// after a priority change (0x00A60810).
#[test]
fn unnamed_query_follows_tree_priority_changes() {
    let mut s = set(&["a", "b", "c"]);
    for (first, lengths, expected, visits) in [
        (None, [None, Some(2.0), Some(3.0)], Some(2.0), &["a", "b"][..]),
        (Some("c"), [None, Some(2.0), Some(3.0)], Some(3.0), &["c"]),
        (Some("c"), [None, None, None], None, &["c", "a", "b"]),
    ] {
        if let Some(first) = first {
            s.move_tree(first, 0);
        }
        let asked = std::cell::RefCell::new(Vec::new());
        let answer = s.ask("", |tree| {
            asked.borrow_mut().push(tree.to_owned());
            match tree {
                "a" => lengths[0],
                "b" => lengths[1],
                "c" => lengths[2],
                _ => panic!("unexpected tree {tree}"),
            }
        });
        assert_eq!(answer, expected);
        assert_eq!(asked.into_inner(), visits);
    }
}

/// 0x00813E82: `FindNode` answers -1, and the -1.0 of 0x00AE2E00 stored at 0x00813E61 is returned untouched;
/// 0x00813EB1..0x00813EB6: a found entry's answer (`Entry::GetClipLength` 0x00811CE0) is the answer, unchanged: a
/// length, zero, and the entry's own -1.0 where it holds no clip.
#[test]
fn model_animation_tree_get_clip_length_0x00813e60_answers_the_entrys_length_or_minus_one() {
    assert_eq!(model_animation_tree_get_clip_length(None), -1.0);
    for length in [2.267, 0.0, -1.0] {
        assert_eq!(model_animation_tree_get_clip_length(Some(length)), length);
    }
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
    assert_eq!(seconds, -1.0);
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

/// `AnimBase::AddTree` (0x00A61B10) sets `isOverrideTree = (flags >> 4) & 1` for `OverrideTree` (`0x1f`), and
/// `AnimBase::FindTreeNameForClip` (0x00A5E730) skips `isOverrideTree` entries so monsters do not play their own
/// victim sync animations on themselves. Lending the same tree via `ApplyAnimationTree` (`0x0f`) clears the flag.
#[test]
fn override_tree_is_skipped_by_unnamed_lookups_until_applied_normally() {
    let appearance = AppearanceTrees {
        model: "c_ogrea.anb".into(),
        override_tree: "c_ogre_ov.anb".into(),
        ..AppearanceTrees::default()
    };
    let mut s = TreeSet::for_appearance(&appearance, false, &|_| false);
    assert_eq!(order(&s), ["c_ogrea", "c_ogre_ov"]);
    assert_eq!(s.playable_names().collect::<Vec<_>>(), ["c_ogrea"]);

    assert_eq!(s.ask("", |tree| (tree == "c_ogre_ov").then_some(tree.to_owned())), None);
    // Explicit named tree lookup still sees it.
    assert_eq!(
        s.ask("c_ogre_ov", |tree| Some(tree.to_owned())).as_deref(),
        Some("c_ogre_ov")
    );

    // Lending via APPLY_FIRST clears `is_override_tree` (flags 0x0f) and moves it to index 0.
    s.apply(APPLY_FIRST, "c_ogre_ov.anb", None);
    assert_eq!(s.playable_names().collect::<Vec<_>>(), ["c_ogre_ov", "c_ogrea"]);
    assert_eq!(
        s.ask("", |tree| (tree == "c_ogre_ov").then_some(tree.to_owned()))
            .as_deref(),
        Some("c_ogre_ov")
    );
}

/// When a row's node is sought by its id, the animation set shall ask every tree of its list in order, an override
/// tree as any other, and answer the first node found: the walk tests each record's id map alone
/// (AnimBase.cpp:1043-1058), and `isOverrideTree` is read by `FindTreeNameForClip` only (0x00A5E730).
/// [AnimBase::FindNodeByAnimationId 0x00A5E500]
#[test]
fn find_node_by_animation_id_0x00a5e500_asks_an_override_tree_as_any_other() {
    let appearance = AppearanceTrees {
        model: "c_ogrea.anb".into(),
        override_tree: "c_ogre_ov.anb".into(),
        ..AppearanceTrees::default()
    };
    let s = TreeSet::for_appearance(&appearance, false, &|_| false);
    assert_eq!(order(&s), ["c_ogrea", "c_ogre_ov"]);
    let asked = std::cell::RefCell::new(Vec::new());
    let found = s.find_node_by_animation_id(99, |tree, row| {
        asked.borrow_mut().push((tree.to_owned(), row));
        (tree == "c_ogre_ov").then(|| tree.to_owned())
    });
    assert_eq!(found.as_deref(), Some("c_ogre_ov"));
    assert_eq!(
        asked.into_inner(),
        [("c_ogrea".to_owned(), 99), ("c_ogre_ov".to_owned(), 99)]
    );
    // A node both trees hold is the first tree's, the list's order deciding.
    assert_eq!(
        s.find_node_by_animation_id(99, |tree, _| Some(tree.to_owned()))
            .as_deref(),
        Some("c_ogrea")
    );
    assert_eq!(s.find_node_by_animation_id(0, |tree, _| Some(tree.to_owned())), None);
}

/// `AnimBase::RemoveTree` (0x00A62030) strips `.anb`, `.cub`, and `.dlb` and removes by exact case match.
#[test]
fn remove_tree_strips_cub_and_dlb_and_matches_case_sensitively() {
    let mut s = set(&["a", "b", "Scene"]);
    s.apply(REMOVE, "a.cub", None);
    s.apply(REMOVE, "b.DLB", None);
    s.apply(REMOVE, "scene.anb", None);
    assert_eq!(order(&s), ["Scene"]);
    s.apply(REMOVE, "Scene.anb", None);
    assert!(order(&s).is_empty());
}

/// `CCCreature::ApplyAnimationTree` (0x006B5B30) deduplicates `temporaryAnimationTrees` via `FindOrAppend`.
#[test]
fn apply_animation_tree_deduplicates_temporary_trees() {
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    let mut world = World::default();
    let creature = world.add(ObjectType::Creature, "hero", "", world.module(), Default::default());
    world.apply_animation_tree(creature, APPLY_FIRST, "temp.anb", true);
    world.apply_animation_tree(creature, APPLY_FIRST, "temp.anb", true);
    world.apply_animation_tree(creature, APPLY, "other.anb", true);
    assert_eq!(
        world.creature(creature).unwrap().temporary_trees,
        vec!["temp.anb".to_owned(), "other.anb".to_owned()]
    );
}
